# er-engine drains down before it drains up

_Area: service-state._

_Amends ADR 0098._

## Context

er-engine is Transitional in `architecture.json` (ADR 0098). Its last third (`ai`, `storage`, `store_registry`, `ports`, `config`, `review_flow_driver`) is held together by the store handle and the kinds the registry names. A module that moves up to er-service while it still uses the engine turns its internal paths into service-to-engine references.

## Decision

Code moves in two directions:

- Pure types and rules sink to er-core (ADR 0084), disk to er-store, and agent argv, runtime and prompts to er-agent. These sinks go first and leave engine re-exports.
- Orchestration lifts to er-service only when the lift lowers the production count of service-to-engine references.
- The registry's composition lives with the service, and each crate that owns kinds registers them (ADR 0063, ADR 0070).
- A kind moves with its `KIND`, `VERSION`, template and serde attributes unchanged.
- er-service takes use cases, workflows and composition only. It receives nothing that could sink.

## Consequences

- er-agent gains an er-core dependency, adapter to core, the pattern er-git and er-store already follow.
- A shrink-only count of production references holds the order.
- The Git-taking slug functions are the last engine code to go.

## Outcome

The drain finished and `er-engine` was deleted in #1019. The shrink-only count of service-to-engine references (`er-service-engine-imports.json`) and its `just engine-drain` gate are retired with it.
