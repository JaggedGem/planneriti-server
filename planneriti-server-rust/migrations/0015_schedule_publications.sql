CREATE TABLE schedule_publications (
  id UUID PRIMARY KEY,
  schedule_kind schedule_kind NOT NULL,
  snapshot_id UUID NOT NULL,
  round_id UUID,
  reason publication_reason NOT NULL,
  published_at TIMESTAMPTZ NOT NULL,
  verified_at TIMESTAMPTZ NOT NULL,
  superseded_at TIMESTAMPTZ,
  published_by UUID,
  CONSTRAINT schedule_publications_kind_snapshot_fk
    FOREIGN KEY (schedule_kind, snapshot_id) REFERENCES schedule_snapshots (schedule_kind, id),
  CONSTRAINT schedule_publications_kind_round_fk
    FOREIGN KEY (schedule_kind, round_id) REFERENCES consensus_rounds (schedule_kind, id),
  CONSTRAINT schedule_publications_consensus_requires_round CHECK (
    reason <> 'consensus_accepted' OR round_id IS NOT NULL
  ),
  CONSTRAINT schedule_publications_verification_time CHECK (verified_at <= published_at),
  CONSTRAINT schedule_publications_supersession_time CHECK (superseded_at >= published_at)
);

CREATE UNIQUE INDEX uq_schedule_publications_current
ON schedule_publications (schedule_kind)
WHERE superseded_at IS NULL;

CREATE INDEX idx_schedule_publications_kind_published_at
ON schedule_publications (schedule_kind, published_at DESC);
