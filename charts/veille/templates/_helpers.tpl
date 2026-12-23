{{/*
Expand the name of the chart.
*/}}
{{- define "veille.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" }}
{{- end }}

{{/*
Create a default fully qualified app name.
We truncate at 63 chars because some Kubernetes name fields are limited to this (by the DNS naming spec).
If release name contains chart name it will be used as a full name.
*/}}
{{- define "veille.fullname" -}}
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

{{/*
Create chart name and version as used by the chart label.
*/}}
{{- define "veille.chart" -}}
{{- printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
{{- end }}

{{/*
Common labels
*/}}
{{- define "veille.labels" -}}
helm.sh/chart: {{ include "veille.chart" . }}
{{ include "veille.selectorLabels" . }}
{{- if .Chart.AppVersion }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
{{- end }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end }}

{{/*
Selector labels
*/}}
{{- define "veille.selectorLabels" -}}
app.kubernetes.io/name: {{ include "veille.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{/*
Create the name of the service account to use
*/}}
{{- define "veille.serviceAccountName" -}}
{{- if .Values.serviceAccount.create }}
{{- default (include "veille.fullname" .) .Values.serviceAccount.name }}
{{- else }}
{{- default "default" .Values.serviceAccount.name }}
{{- end }}
{{- end }}

{{/*
Labels and selector of a component: a dict with the root context and the component
*/}}
{{- define "veille.componentLabels" -}}
{{ include "veille.labels" .root }}
app.kubernetes.io/component: {{ .component }}
{{- end }}

{{- define "veille.componentSelectorLabels" -}}
{{ include "veille.selectorLabels" .root }}
app.kubernetes.io/component: {{ .component }}
{{- end }}

{{/*
Name of the image, by default in the version of this chart
*/}}
{{- define "veille.image" -}}
{{ .Values.image.repository }}:{{ .Values.image.tag | default .Chart.AppVersion }}
{{- end }}

{{- define "veille.relayName" -}}
{{ include "veille.fullname" . | trunc 57 | trimSuffix "-" }}-relay
{{- end }}

{{/*
The secret that gives the relays their access: written by Veille, or by the owner for a Veille that runs elsewhere
*/}}
{{- define "veille.relaySecretName" -}}
{{- default (include "veille.relayName" .) .Values.relay.existingSecret }}
{{- end }}
