# ADR 0001: Record Architecture Decisions

| Field | Value |
|---|---|
| **Date** | 2026-04-05 |
| **Status** | Accepted |
| **Deciders** | Aether Core Team |

---

## Context

Architectural decisions in complex distributed systems are frequently made
under time pressure, with limited context visible to future contributors.
Without a systematic record, the rationale behind key choices — and the
alternatives considered — is lost over time. This leads to:

- Repeated debates about settled questions
- Inadvertent reversals of intentional design choices
- Slow onboarding for new engineers unfamiliar with the system's history

The Aether project involves several non-trivial design decisions: the choice
of content-addressable storage over a relational model, the selection of ONNX
Runtime over a sidecar embedding service, the use of `stateright` for formal
model checking. These decisions warrant an audit trail.

## Decision

We will use **Architecture Decision Records (ADRs)** to document significant
architectural choices made during the development of Aether.

Each ADR is a short Markdown document that captures:

- **Context** — what forces and constraints prompted the decision.
- **Decision** — the choice made, stated clearly and positively.
- **Consequences** — both positive and negative outcomes, including trade-offs.
- **Alternatives considered** — what was rejected and why.

ADRs are stored in `docs/adr/` and numbered sequentially with a four-digit
zero-padded prefix (`0001-`, `0002-`, …). Once accepted, an ADR is immutable:
to reverse a decision, create a new ADR that supersedes it rather than editing
the original.

### Template

```markdown
# ADR NNNN: <Title>

| Field | Value |
|---|---|
| **Date** | YYYY-MM-DD |
| **Status** | Proposed / Accepted / Superseded by NNNN |
| **Deciders** | <names or teams> |

## Context
## Decision
## Consequences
## Alternatives Considered
## References
```

## Consequences

**Positive:**

- Future contributors have institutional context for existing design choices.
- Reversals require a new ADR, creating an audit trail and preventing silent
  drift.
- Onboarding time is reduced: engineers can read the ADR log to understand
  *why* the system works the way it does, not just *how*.

**Negative:**

- Small, ongoing overhead to document decisions as they are made.
- ADRs can become stale if statuses are not updated when decisions are
  superseded.

## Alternatives Considered

| Alternative | Reason Rejected |
|---|---|
| Inline code comments | Cannot capture cross-cutting decisions; not searchable as a corpus |
| Confluence / wiki | Prone to link rot; decoupled from the code that implements the decision |
| GitHub issues | Mutable; discussion threads obscure the final decision |
| Nothing (status quo) | Well-documented costs of undocumented architectural debt |

## References

- M. Nygard, ["Documenting Architecture Decisions"](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions) (2011)
- [ADR GitHub Organisation](https://adr.github.io)
- [MADR: Markdown Architectural Decision Records](https://adr.github.io/madr/)
