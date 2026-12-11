# SIKKATU — Project Status

Overall estimated progress: 8.8%
Current stage: Phase 1
Development status: Active development

## Overall Progress

SIKKATU is an open-source engineering software project under active development.

The initial repository infrastructure has been established, and the first technical prototypes have been implemented and tested.

Estimated overall project completion: 8.8%.

This is an indicative estimate of implementation progress against the planned project scope.

## Development Progress

| Phase | Name | Progress |
| --- | --- | --- |
| 0 | Platform Validation and Technical Prototypes | 88% |
| 1 | Model and Journal | 25% |
| 2 | Core Application Foundation | 0% |
| 3 | Architectural Design | 0% |
| 4 | Structural Analysis | 0% |
| 5 | Reinforcement and Quantities | 0% |
| 6 | Engineering Analysis and Documentation | 0% |
| 7 | Editing, Evaluation and v1 Acceptance | 0% |
| 8 | Building Engineering Systems | 0% |

Phase percentages represent estimated completion within each phase. The overall percentage is calculated separately across the complete project scope.

## Phase 0 — Platform Validation and Technical Prototypes

Estimated completion: 88%

Phase 0 contains six independent technical validation work items.

| PR | Work item | Status |
| --- | --- | --- |
| 0.1 | Platform validation | Completed |
| 0.2 | Geometry prototype | Completed |
| 0.3 | Drawing interoperability | Partially completed |
| 0.4 | IFC interoperability | Completed |
| 0.5 | Structural calculation validation | Completed |
| 0.6 | Application integration validation | Completed |

### Verified Results

- Target ARM64 environment successfully validated.
- Initial build toolchain and system compatibility checks completed.
- Geometry prototype tested against 29 reference cases.
- Geometry results compared across x86_64 and ARM64.
- Cross-platform test outputs matched byte-for-byte.
- Initial DXF writing and read-back implemented.
- Basic drawing entities, text and layers tested.
- Additional drawing validation remains in progress.
- IFC writing and reading validated on a two-storey house model with 5,227 reinforcing bars.
- IFC files matched byte-for-byte between x86_64 and ARM64 and opened in SikkatuCAD on the tablet.
- Structural solver validated on the tablet: reference beams, frames, springs, pile caps and modal analysis match hand calculations; all acceptance checks pass on ARM64.
- Solver results are byte-for-byte repeatable; the ARM64 solver build is published once and pinned by checksum.
- Operit integration verified on the tablet: the assistant reaches the designer over local HTTP (the main route), MCP and the terminal, with Cyrillic intact, long operations as jobs, file locks in the Linux environment and files delivered to SikkatuCAD.

Phase 0 is not yet complete.

## Current Development Stage

Phase 1 — Model and Journal
