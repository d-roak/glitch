# Migration inventory

On 2026-09-16, the former product stack was retired from the active tree. It included the public webapp, API/waitlist, strategy graph, CEX/DEX/prediction-market connectors, visualisation, Docker deployment and duplicated component repositories.

The obsolete local repositories and their retired copies were deleted on 2026-09-16 at the owner's request. The active repository has no submodules or dependencies on separate project repositories. Historical git commits remain available in this repository.

The canonical local directory is `glitch/`. GitHub deletion was verified: the retired `glitch-api`, `glitch-core`, `glitch-data`, `glitch-docs`, `glitch-engine`, `glitch-execution`, `glitch-infra`, `glitch-webapp`, `strategies` and `research` repositories no longer exist in the organization. Their issues and pull requests were removed with them.

The consolidation and historical research were committed as `fb2ba88`, followed by research-validation work in `b6facc8`. At the owner's explicit request, both commits were pushed to `main` on 2026-09-16. Knowledge was independently pushed to its own `main` at `299e237`; neither repository links to the other.

Retained ideas, rewritten in the active code where useful: decimal accounting, replay-oriented research, moving-average baseline, historical data validation and circuit-breaker requirements. No legacy executable component is a supported dependency.
