# Quorum database migrations

The Rust service applies these PostgreSQL migrations through SQLx on startup.
Migration `0009` defines the shared enums. Migrations `0010` through `0016`
create contributors, consensus rounds, candidates, observations, snapshots,
publications, and reputation events in dependency order.

## Design decisions

- The candidates migration adds the winning-candidate foreign key as soon as
  both tables exist. Rounds enter `collecting` without a winner, so the
  constraint can be checked immediately. The database records open rounds as
  `collecting` and records expiry without quorum as `expired`, with
  `no_quorum` as the resolution when supplied.
- Each round persists its normalization version in a typed column. A composite
  foreign key requires every candidate to use that version and prevents changing
  it once the round has a candidate. Other composite foreign keys keep winners,
  observations, and snapshot provenance in the right round and enforce
  schedule-kind consistency for snapshots and publications.
- Contributors can have a null attestation timestamp until they are verified.
  The Rust model represents this with `Option<DateTime<Utc>>`. Observation
  retries are identified by contributor and request ID. The stored request hash
  allows the service to verify that a retry carries the same request contents.
- Snapshot payloads are immutable at the database level. Snapshots with
  identical content can retain distinct provenance, and publications can refer
  to a snapshot from an earlier round. To publish or roll back, supersede the
  current publication and insert a new publication in the same transaction.
  Referenced snapshots are protected by foreign keys.
- Admin attribution columns use UUIDs, matching the Rust `AdminId`. They can
  outlive the login sessions through which admin actions were performed.
- Automatic rewards use the domain's `consensus_agreement` event kind. The
  partial unique index permits one such event per contributor and round. Every
  event stores the effective delta between its prior and resulting reputation.
