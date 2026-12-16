---
name: terraform-infra
description: Writes infrastructure as code with Terraform or OpenTofu: modules, remote state, variables and outputs, least-privilege IAM, plan review and drift checks, never applying without the user. Use for cloud infrastructure changes.
---

# Terraform infrastructure

## Steps
1. Layout: `modules/` for reusable parts, `envs/<name>/` per environment, remote state with locking (configured by the user).
2. Pin provider versions; format with `terraform fmt`, validate with `terraform validate`, lint with tflint if installed.
3. Least privilege IAM; encryption on by default; no public buckets unless intended.
4. Variables with types and descriptions; sensitive outputs marked `sensitive`.
5. Run `terraform plan` and summarize the changes (adds, changes, destroys) for the user; the user decides on `apply`.

## Checks
- No credentials in `.tf` files or state committed to Git.
