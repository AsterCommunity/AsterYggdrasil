{{- define "asteryggdrasil.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" }}
{{- end }}

{{- define "asteryggdrasil.fullname" -}}
{{- if .Values.fullnameOverride }}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" }}
{{- else }}
{{- $name := default .Chart.Name .Values.nameOverride }}
{{- if contains $name .Release.Name }}
{{- .Release.Name | trunc 63 | trimSuffix "-" }}
{{- else }}
{{- printf "%s-%s" .Release.Name $name | trunc 63 | trimSuffix "-" }}
{{- end }}
{{- end }}
{{- end }}

{{- define "asteryggdrasil.fullnameWithSuffix" -}}
{{- $suffix := .suffix | trimPrefix "-" -}}
{{- $baseLength := sub 62 (len $suffix) | int -}}
{{- $base := include "asteryggdrasil.fullname" .context | trunc $baseLength | trimSuffix "-" -}}
{{- printf "%s-%s" $base $suffix -}}
{{- end }}

{{- define "asteryggdrasil.clusterConfigName" -}}
{{- include "asteryggdrasil.fullnameWithSuffix" (dict "context" . "suffix" "cluster") -}}
{{- end }}

{{- define "asteryggdrasil.chart" -}}
{{- printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
{{- end }}

{{- define "asteryggdrasil.selectorLabels" -}}
app.kubernetes.io/name: {{ include "asteryggdrasil.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{- define "asteryggdrasil.labels" -}}
helm.sh/chart: {{ include "asteryggdrasil.chart" . }}
{{ include "asteryggdrasil.selectorLabels" . }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end }}

{{- define "asteryggdrasil.secretName" -}}
{{- required "existingSecret must name a Secret containing the AsterYggdrasil cluster credentials" .Values.existingSecret }}
{{- end }}

{{- define "asteryggdrasil.image" -}}
{{- if .Values.image.digest }}
{{- printf "%s@%s" .Values.image.repository .Values.image.digest }}
{{- else }}
{{- printf "%s:%s" .Values.image.repository (.Values.image.tag | default .Chart.AppVersion) }}
{{- end }}
{{- end }}

{{/* Match Forge/Aster config environment key folding: case-insensitive, dotted paths and __ are equivalent. */}}
{{- define "asteryggdrasil.canonicalEnvKey" -}}
{{- regexReplaceAll "\\[[0-9-]+\\]" (replace "." "__" (upper .)) "" -}}
{{- end }}

{{- define "asteryggdrasil.isSensitiveEnvKey" -}}
{{- $key := include "asteryggdrasil.canonicalEnvKey" . -}}
{{- $sensitiveKeys := list
  "ASTER__AUTH__JWT_SECRET"
  "ASTER__SECRETS__MASTER_KEY"
  "ASTER__OBJECT_STORAGE__S3__ACCESS_KEY_ID"
  "ASTER__OBJECT_STORAGE__S3__SECRET_ACCESS_KEY"
-}}
{{- if or
  (has $key $sensitiveKeys)
  (regexMatch "^ASTER__(DATABASE__URL|CACHE__ENDPOINT|CONFIG_SYNC__ENDPOINT|OBSERVABILITY__OTLP_METRICS__HEADERS)($|__)" $key)
-}}true{{- else -}}false{{- end -}}
{{- end }}

{{- define "asteryggdrasil.validateValues" -}}
{{- if and (not .Values.image.tag) (not .Values.image.digest) }}
{{- fail "set either image.tag or image.digest" }}
{{- end }}
{{- if not .Values.existingSecret }}
{{- fail "existingSecret must name a Secret containing the AsterYggdrasil cluster credentials" }}
{{- end }}
{{- if not .Values.objectStorage.s3.bucket }}
{{- fail "objectStorage.s3.bucket is required for the cluster object storage" }}
{{- end }}
{{- if and (eq .Values.objectStorage.backend "minio") (not .Values.objectStorage.s3.endpoint) }}
{{- fail "objectStorage.s3.endpoint is required when objectStorage.backend is minio" }}
{{- end }}
{{- if .Values.podDisruptionBudget.enabled }}
{{- $minSet := ne (toString .Values.podDisruptionBudget.minAvailable) "" }}
{{- $maxSet := ne (toString .Values.podDisruptionBudget.maxUnavailable) "" }}
{{- if eq $minSet $maxSet }}
{{- fail "podDisruptionBudget must set exactly one of minAvailable or maxUnavailable" }}
{{- end }}
{{- end }}
{{- $chartManagedEnvKeys := list
  "ASTER__DEPLOYMENT__PROFILE"
  "ASTER__SERVER__HOST"
  "ASTER__SERVER__PORT"
  "ASTER__SERVER__TEMP_DIR"
  "ASTER__CACHE__BACKEND"
  "ASTER__CACHE__ENDPOINT"
  "ASTER__CACHE__ENDPOINT__BASE_URL"
  "ASTER__CACHE__ENDPOINT__USERNAME"
  "ASTER__CACHE__ENDPOINT__PASSWORD"
  "ASTER__CONFIG_SYNC__BACKEND"
  "ASTER__CONFIG_SYNC__ENDPOINT"
  "ASTER__CONFIG_SYNC__ENDPOINT__BASE_URL"
  "ASTER__CONFIG_SYNC__ENDPOINT__USERNAME"
  "ASTER__CONFIG_SYNC__ENDPOINT__PASSWORD"
  "ASTER__OBJECT_STORAGE__BACKEND"
  "ASTER__OBJECT_STORAGE__S3__ENDPOINT"
  "ASTER__OBJECT_STORAGE__S3__REGION"
  "ASTER__OBJECT_STORAGE__S3__BUCKET"
  "ASTER__OBJECT_STORAGE__S3__BASE_PATH"
  "ASTER__OBJECT_STORAGE__S3__FORCE_PATH_STYLE"
  "ASTER__OBJECT_STORAGE__S3__ACCESS_KEY_ID"
  "ASTER__OBJECT_STORAGE__S3__SECRET_ACCESS_KEY"
  "ASTER__DATABASE__URL"
  "ASTER__AUTH__JWT_SECRET"
  "ASTER__SECRETS__MASTER_KEY"
}}
{{- range $key, $_ := .Values.config.extra }}
{{- if eq (include "asteryggdrasil.isSensitiveEnvKey" $key) "true" }}
{{- fail (printf "config.extra must not contain sensitive key %s; provide it through existingSecret" $key) }}
{{- else if has (include "asteryggdrasil.canonicalEnvKey" $key) $chartManagedEnvKeys }}
{{- fail (printf "config.extra must not override chart-managed key %s" $key) }}
{{- end }}
{{- end }}
{{- range $entry := .Values.extraEnv }}
{{- $name := get $entry "name" | default "" }}
{{- if eq (include "asteryggdrasil.isSensitiveEnvKey" $name) "true" }}
{{- fail (printf "extraEnv must not define sensitive key %s; provide it through existingSecret" $name) }}
{{- else if has (include "asteryggdrasil.canonicalEnvKey" $name) $chartManagedEnvKeys }}
{{- fail (printf "extraEnv must not override chart-managed key %s" $name) }}
{{- end }}
{{- end }}
{{- range $key := list "app.kubernetes.io/name" "app.kubernetes.io/instance" "app.kubernetes.io/component" }}
{{- if hasKey $.Values.podLabels $key }}
{{- fail (printf "podLabels must not override Deployment selector label %s" $key) }}
{{- end }}
{{- end }}
{{- end }}

{{- define "asteryggdrasil.workloadName" -}}
{{- if .Values.runtimeRole -}}
{{- include "asteryggdrasil.fullnameWithSuffix" (dict "context" . "suffix" .Values.runtimeRole) -}}
{{- else -}}
{{- include "asteryggdrasil.fullname" . -}}
{{- end -}}
{{- end }}
