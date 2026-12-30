#!/usr/bin/env python3
"""Render role deployments and assert routing, scaling and isolation contracts.

Requires PyYAML 6.0.3, Helm and kubectl. Does not contact a Kubernetes cluster.
"""
import subprocess
import tempfile
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[1]
CHART = "deploy/helm/asteryggdrasil"


def helm(*args):
    result = subprocess.run(
        ["helm", "template", "asteryggdrasil", CHART, *args],
        cwd=ROOT, capture_output=True, text=True, check=True,
    )
    return [doc for doc in yaml.safe_load_all(result.stdout) if doc]


def kustomize(path):
    rendered = subprocess.check_output(["kubectl", "kustomize", path], cwd=ROOT, text=True)
    return [doc for doc in yaml.safe_load_all(rendered) if doc]


def check_split(test, docs):
    workloads = [doc for doc in docs if doc["kind"] == "Deployment"]
    test.assertEqual(len(workloads), 2)
    roles = {}
    for workload in workloads:
        pod = workload["spec"]["template"]
        role = pod["metadata"]["labels"]["app.kubernetes.io/component"]
        roles[role] = workload
        test.assertEqual(pod["spec"]["containers"][0]["args"], ["serve", role])
        test.assertEqual(workload["spec"]["selector"]["matchLabels"]["app.kubernetes.io/component"], role)
        test.assertEqual(pod["spec"]["containers"][0]["readinessProbe"]["httpGet"]["path"], "/health/ready")
        test.assertEqual(pod["spec"]["containers"][0]["livenessProbe"]["httpGet"]["path"], "/health")
        spread = pod["spec"]["topologySpreadConstraints"][0]["labelSelector"]["matchLabels"]
        test.assertEqual(spread["app.kubernetes.io/component"], role)
    test.assertEqual(set(roles), {"api", "worker"})
    business = next(doc for doc in docs if doc["kind"] == "Service" and doc["metadata"]["name"] == "asteryggdrasil")
    test.assertEqual(business["spec"]["selector"]["app.kubernetes.io/component"], "api")
    test.assertEqual(business["spec"]["selector"]["app.kubernetes.io/name"], "asteryggdrasil")
    worker_labels = roles["worker"]["spec"]["template"]["metadata"]["labels"]
    test.assertFalse(all(worker_labels.get(key) == value for key, value in business["spec"]["selector"].items()))
    pdbs = [doc for doc in docs if doc["kind"] == "PodDisruptionBudget"]
    test.assertEqual(len(pdbs), 2)
    return roles


class RoleManifests(unittest.TestCase):
    def test_managed_environment_aliases_are_rejected_before_rendering(self):
        for key in [
            "ASTER__AUTH.JWT_SECRET",
            "aster__auth__jwt_secret",
            "ASTER__Auth.Jwt_Secret",
            "ASTER__deployment.profile",
            "ASTER__SERVER.TEMP_DIR",
            "ASTER__SECRETS.MASTER_KEY",
            "ASTER__OBJECT_STORAGE.S3.ENDPOINT",
            "ASTER__AUTH__JWT_SECRET[0]",
            "ASTER__CACHE.ENDPOINT.PASSWORD",
        ]:
            for source in ["config.extra", "extraEnv"]:
                with self.subTest(key=key, source=source), tempfile.NamedTemporaryFile(mode="w", suffix=".yaml") as values:
                    data = {"config": {"extra": {key: "attacker"}}} if source == "config.extra" else {"extraEnv": [{"name": key, "value": "attacker"}]}
                    yaml.safe_dump(data, values)
                    values.flush()
                    with self.assertRaises(subprocess.CalledProcessError):
                        helm("-f", values.name)

    def test_supplemental_envfrom_keeps_explicit_managed_sources(self):
        with tempfile.NamedTemporaryFile(mode="w", suffix=".yaml") as values:
            yaml.safe_dump({"extraEnvFrom": [{"configMapRef": {"name": "supplemental"}}]}, values)
            values.flush()
            workloads = [doc for doc in helm("-f", values.name) if doc["kind"] == "Deployment"]
        container = workloads[0]["spec"]["template"]["spec"]["containers"][0]
        self.assertIn({"configMapRef": {"name": "supplemental"}}, container["envFrom"])
        profile = next(entry for entry in container["env"] if entry["name"] == "ASTER__DEPLOYMENT__PROFILE")
        self.assertEqual(profile["valueFrom"]["configMapKeyRef"]["key"], "ASTER__DEPLOYMENT__PROFILE")
        jwt = next(entry for entry in container["env"] if entry["name"] == "ASTER__AUTH__JWT_SECRET")
        self.assertEqual(jwt["valueFrom"]["secretKeyRef"]["key"], "ASTER__AUTH__JWT_SECRET")
        master = next(entry for entry in container["env"] if entry["name"] == "ASTER__SECRETS__MASTER_KEY")
        self.assertEqual(master["valueFrom"]["secretKeyRef"]["key"], "ASTER__SECRETS__MASTER_KEY")

    def test_nonmanaged_supplemental_configuration_is_preserved(self):
        with tempfile.NamedTemporaryFile(mode="w", suffix=".yaml") as values:
            yaml.safe_dump({
                "config": {"extra": {"ASTER__LOGGING.LEVEL": "info"}},
                "extraEnv": [{"name": "ASTER__AUTH__PASSWORD_HASH_MAX_CONCURRENCY", "value": "2"}],
            }, values)
            values.flush()
            docs = helm("-f", values.name)
        config = next(doc for doc in docs if doc["kind"] == "ConfigMap")
        self.assertEqual(config["data"]["ASTER__LOGGING.LEVEL"], "info")
        workload = next(doc for doc in docs if doc["kind"] == "Deployment")
        self.assertIn(
            {"name": "ASTER__AUTH__PASSWORD_HASH_MAX_CONCURRENCY", "value": "2"},
            workload["spec"]["template"]["spec"]["containers"][0]["env"],
        )

    def test_default_remains_all_in_one(self):
        docs = helm()
        workloads = [doc for doc in docs if doc["kind"] == "Deployment"]
        self.assertEqual(len(workloads), 1)
        self.assertEqual(workloads[0]["spec"]["template"]["spec"]["containers"][0]["args"], ["serve", "all"])
        selector = {"app.kubernetes.io/name": "asteryggdrasil", "app.kubernetes.io/instance": "asteryggdrasil"}
        self.assertEqual(workloads[0]["spec"]["selector"]["matchLabels"], selector)
        self.assertEqual(workloads[0]["spec"]["template"]["metadata"]["labels"]["app.kubernetes.io/component"], "all")
        self.assertEqual(workloads[0]["spec"]["replicas"], 2)
        for doc in docs:
            if doc["kind"] == "Service":
                self.assertEqual(doc["spec"]["selector"]["app.kubernetes.io/name"], "asteryggdrasil")
                self.assertEqual(doc["spec"]["selector"].get("app.kubernetes.io/component"), None)
            elif doc["kind"] == "PodDisruptionBudget":
                selector = doc["spec"]["selector"]["matchLabels"]
                self.assertEqual(selector["app.kubernetes.io/name"], "asteryggdrasil")
                self.assertEqual(selector.get("app.kubernetes.io/component"), None)
        self.assertFalse(any(doc["kind"] in ("Secret", "StatefulSet") for doc in docs))

    def test_cluster_contract_and_security_defaults(self):
        docs = helm()
        config = next(doc for doc in docs if doc["kind"] == "ConfigMap")
        self.assertEqual(config["data"]["ASTER__DEPLOYMENT__PROFILE"], "cluster")
        self.assertEqual(config["data"]["ASTER__CACHE__BACKEND"], "redis")
        self.assertEqual(config["data"]["ASTER__CONFIG_SYNC__BACKEND"], "redis")
        self.assertEqual(config["data"]["ASTER__OBJECT_STORAGE__BACKEND"], "s3")
        self.assertEqual(config["data"]["ASTER__OBJECT_STORAGE__S3__BUCKET"], "asteryggdrasil")
        container = next(doc for doc in docs if doc["kind"] == "Deployment")["spec"]["template"]["spec"]["containers"][0]
        pod = next(doc for doc in docs if doc["kind"] == "Deployment")["spec"]["template"]["spec"]
        self.assertFalse(pod["automountServiceAccountToken"])
        self.assertEqual(pod["securityContext"]["runAsUser"], 10001)
        self.assertFalse(pod["securityContext"]["runAsNonRoot"] is False)
        self.assertFalse(container["securityContext"]["allowPrivilegeEscalation"])
        self.assertTrue(container["securityContext"]["readOnlyRootFilesystem"])
        self.assertEqual(container["securityContext"]["capabilities"]["drop"], ["ALL"])
        self.assertEqual(pod["terminationGracePeriodSeconds"], 45)
        self.assertEqual(container["lifecycle"]["preStop"]["exec"]["command"][-1], "sleep 10")
        mounts = {mount["name"]: mount["mountPath"] for mount in container["volumeMounts"]}
        self.assertEqual(mounts, {"data": "/data", "tmp": "/tmp"})
        secret_keys = {
            entry["name"]
            for entry in container["env"]
            if "valueFrom" in entry and "secretKeyRef" in entry["valueFrom"]
        }
        self.assertEqual(secret_keys, {
            "ASTER__DATABASE__URL",
            "ASTER__CACHE__ENDPOINT",
            "ASTER__CONFIG_SYNC__ENDPOINT",
            "ASTER__AUTH__JWT_SECRET",
            "ASTER__SECRETS__MASTER_KEY",
            "ASTER__OBJECT_STORAGE__S3__ACCESS_KEY_ID",
            "ASTER__OBJECT_STORAGE__S3__SECRET_ACCESS_KEY",
        })

    def test_object_storage_values_render_into_configmap(self):
        docs = helm(
            "--set", "objectStorage.backend=minio",
            "--set", "objectStorage.s3.endpoint=http://minio:9000",
            "--set", "objectStorage.s3.region=local",
            "--set", "objectStorage.s3.bucket=textures",
            "--set", "objectStorage.s3.basePath=prod",
            "--set", "objectStorage.s3.forcePathStyle=true",
        )
        config = next(doc for doc in docs if doc["kind"] == "ConfigMap")
        self.assertEqual(config["data"]["ASTER__OBJECT_STORAGE__BACKEND"], "minio")
        self.assertEqual(config["data"]["ASTER__OBJECT_STORAGE__S3__ENDPOINT"], "http://minio:9000")
        self.assertEqual(config["data"]["ASTER__OBJECT_STORAGE__S3__REGION"], "local")
        self.assertEqual(config["data"]["ASTER__OBJECT_STORAGE__S3__BUCKET"], "textures")
        self.assertEqual(config["data"]["ASTER__OBJECT_STORAGE__S3__BASE_PATH"], "prod")
        self.assertEqual(config["data"]["ASTER__OBJECT_STORAGE__S3__FORCE_PATH_STYLE"], "true")

    def test_independent_resources_and_zero_workers(self):
        roles = check_split(self, helm("--set", "split.enabled=true", "--set", "split.api.replicaCount=3", "--set", "split.worker.replicaCount=0"))
        self.assertEqual(roles["api"]["spec"]["replicas"], 3)
        self.assertEqual(roles["worker"]["spec"]["replicas"], 0)
        resources = lambda role: roles[role]["spec"]["template"]["spec"]["containers"][0]["resources"]
        self.assertNotEqual(resources("api"), resources("worker"))

    def test_hpa_owns_replica_count_and_targets_the_right_role(self):
        docs = helm("--set", "split.enabled=true", "--set", "split.worker.autoscaling.enabled=true")
        roles = check_split(self, docs)
        self.assertNotIn("replicas", roles["worker"]["spec"])
        hpa = next(doc for doc in docs if doc["kind"] == "HorizontalPodAutoscaler")
        self.assertEqual(hpa["spec"]["scaleTargetRef"]["apiVersion"], "apps/v1")
        self.assertEqual(hpa["spec"]["scaleTargetRef"]["kind"], "Deployment")
        self.assertEqual(hpa["spec"]["scaleTargetRef"]["name"], roles["worker"]["metadata"]["name"])
        self.assertEqual(hpa["spec"]["metrics"][0]["resource"]["target"]["averageUtilization"], 80)

    def test_single_workload_hpa_omits_replicas(self):
        docs = helm("--set", "autoscaling.enabled=true", "--set", "autoscaling.minReplicas=2", "--set", "autoscaling.maxReplicas=6")
        workload = next(doc for doc in docs if doc["kind"] == "Deployment")
        self.assertNotIn("replicas", workload["spec"])
        hpa = next(doc for doc in docs if doc["kind"] == "HorizontalPodAutoscaler")
        self.assertEqual(hpa["spec"]["scaleTargetRef"]["name"], workload["metadata"]["name"])
        self.assertEqual(hpa["spec"]["minReplicas"], 2)
        self.assertEqual(hpa["spec"]["maxReplicas"], 6)

    def test_role_names_respect_kubernetes_length_limits(self):
        docs = helm("--set", "split.enabled=true", "--set-string", "fullnameOverride=" + "a" * 63)
        for doc in docs:
            self.assertLessEqual(len(doc["metadata"]["name"]), 63)

    def test_invalid_role_configuration_fails_rendering(self):
        for setting in [
            "split.worker.replicaCount=-1",
            "split.worker.terminationGracePeriodSeconds=1",
            "split.worker.autoscaling.minReplicas=20,split.worker.autoscaling.maxReplicas=10,split.worker.autoscaling.enabled=true",
            "split.api.unknown=true",
            "split.api.autoscaling.targetCPUUtilizationPercentage=101",
        ]:
            with self.subTest(setting=setting), self.assertRaises(subprocess.CalledProcessError):
                helm("--set", "split.enabled=true", "--set", setting)

    def test_invalid_chart_combinations_fail_rendering(self):
        for args in [
            ["--set", "image.tag=", "--set", "image.digest="],
            ["--set", "podDisruptionBudget.maxUnavailable=1"],
            ["--set", "split.enabled=true", "--set", "split.api.podDisruptionBudget.maxUnavailable=1"],
            ["--set", "objectStorage.backend=ftp"],
            ["--set", "objectStorage.s3.bucket="],
            ["--set", "objectStorage.backend=minio", "--set", "objectStorage.s3.endpoint="],
            ["--set-string", "podLabels.app\\.kubernetes\\.io/component=other"],
            ["--set-string", "podLabels.app\\.kubernetes\\.io/name=other"],
            ["--set", "autoscaling.enabled=true", "--set", "autoscaling.minReplicas=10", "--set", "autoscaling.maxReplicas=2"],
        ]:
            with self.subTest(args=args), self.assertRaises(subprocess.CalledProcessError):
                helm(*args)

    def test_kustomize_split_routes_only_to_api(self):
        check_split(self, kustomize("deploy/kubernetes/overlays/split"))

    def test_kustomize_production_overlay_has_pinned_image_and_network_boundary(self):
        docs = kustomize("deploy/kubernetes/overlays/production-example")
        deployment = next(doc for doc in docs if doc["kind"] == "Deployment")
        self.assertTrue(deployment["spec"]["template"]["spec"]["containers"][0]["image"].endswith(":v0.1.0-beta.5"))
        self.assertEqual(
            deployment["spec"]["template"]["spec"]["topologySpreadConstraints"][0]["whenUnsatisfiable"],
            "DoNotSchedule",
        )
        self.assertTrue(any(doc["kind"] == "Ingress" for doc in docs))
        self.assertTrue(any(doc["kind"] == "NetworkPolicy" for doc in docs))
        namespace = next(doc for doc in docs if doc["kind"] == "Namespace")
        self.assertEqual(namespace["metadata"]["labels"]["pod-security.kubernetes.io/enforce"], "restricted")

    def test_kustomize_orbstack_fixture_keeps_external_fixtures_local(self):
        docs = kustomize("deploy/kubernetes/overlays/orbstack")
        names = {doc["metadata"]["name"] for doc in docs if doc["kind"] in ("Deployment", "Service")}
        for expected in ("postgres", "postgres-local", "redis", "redis-local", "rustfs", "rustfs-local", "asteryggdrasil"):
            self.assertIn(expected, names)
        config = next(doc for doc in docs if doc["kind"] == "ConfigMap")
        self.assertEqual(config["data"]["ASTER__OBJECT_STORAGE__S3__ENDPOINT"], "http://rustfs:9000")
        secret = next(doc for doc in docs if doc["kind"] == "Secret" and doc["metadata"]["name"] == "asteryggdrasil-cluster")
        self.assertIn("ASTER__SECRETS__MASTER_KEY", secret["data"])


if __name__ == "__main__":
    unittest.main()
