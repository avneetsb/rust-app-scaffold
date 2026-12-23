# ADR-0005: Isolated Ingress (Caddy) and Egress (Envoy) Containers

- **Status:** Accepted
- **Date:** 2026-12-23

## Decision
Place all application and data containers on an `internal: true` Docker bridge network. Terminate inbound traffic solely through **Caddy 2** (`ingress`, Apache-2.0) and route outbound HTTP(S) solely through **Envoy 1.40** (`egress`, Apache-2.0).

## Consequences
Enforces explicit perimeter boundaries and enables domain allowlisting in `infra/egress/envoy.yaml`.
