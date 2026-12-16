---
name: kubernetes-deploy
description: Writes Kubernetes deployment configuration: Deployments, Services, Ingress, ConfigMaps and Secrets references, probes, resource requests, autoscaling and Helm or Kustomize packaging, ready for the user to apply. Use when a project deploys to Kubernetes.
---

# Kubernetes deployment

## Steps
1. Container first: a small, non-root image with a health endpoint.
2. Manifests (or Helm chart/Kustomize overlays per environment):
   - Deployment with readiness and liveness probes, resource requests/limits, `securityContext` (non-root, read-only root filesystem where possible).
   - Service and Ingress (TLS via the cluster's cert manager).
   - ConfigMap for config; Secrets referenced, never committed in plain text.
   - HorizontalPodAutoscaler on CPU or custom metrics; PodDisruptionBudget.
3. Validate with `kubectl apply --dry-run=client` or `kubeconform`.
4. Document deploy and rollback commands; the user runs them against their cluster.

## Checks
- No `latest` image tags; secrets aren't in Git.
