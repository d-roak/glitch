# Migration inventory

On 2026-09-16, the former product stack was retired from the active tree. It included the public webapp, API/waitlist, strategy graph, CEX/DEX/prediction-market connectors, visualisation, Docker deployment and duplicated component repositories.

The obsolete local repositories and their retired copies were deleted on 2026-09-16 at the owner's request. The active repository has no submodules or dependencies on separate project repositories. Historical git commits remain available in this repository.

The canonical local directory is `glitch/`. GitHub deletion was verified: the retired `glitch-api`, `glitch-core`, `glitch-data`, `glitch-docs`, `glitch-engine`, `glitch-execution`, `glitch-infra`, `glitch-webapp`, `strategies` and `research` repositories no longer exist in the organization. Their issues and pull requests were removed with them. The consolidation and historical research were committed locally as `fb2ba88` on `refactor/hyperliquid-research` after the owner's instruction. No push was performed.

Retained ideas, rewritten in the active code where useful: decimal accounting, replay-oriented research, moving-average baseline, historical data validation and circuit-breaker requirements. No legacy executable component is a supported dependency.
