import { defineRailway, github, project, service, volume } from "railway/iac";

export default defineRailway(() => {
  const asteryggdrasilVolume = volume("asteryggdrasil-volume", { alerts: { usage: { "100": {}, "80": {}, "95": {} } }, allowOnlineResize: true, region: "ams", sizeMB: 500 });
  const asteryggdrasil = service("asteryggdrasil", {
    source: github("AsterCommunity/AsterYggdrasil", { branch: "master", checkSuites: false }),
    build: { buildEnvironment: "V3", builder: "RAILPACK" },
    healthcheck: "/health/ready",
    healthcheckTimeout: 60,
    replicas: { "ams": 1 },
    volumeMounts: { "/data": asteryggdrasilVolume },
    env: { RAILWAY_DOCKERFILE_PATH: "/Dockerfile.railway" },
  });

  return project("AsterYggdrasil Demo", {
    variables: { managed: true },
    resources: [asteryggdrasil, asteryggdrasilVolume],
  });
});
