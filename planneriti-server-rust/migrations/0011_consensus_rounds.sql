CREATE TABLE consensus_rounds (
  id UUID PRIMARY KEY,
  schedule_kind schedule_kind NOT NULL,
  status consensus_round_status NOT NULL,
  opened_at TIMESTAMPTZ NOT NULL,
  min_close_at TIMESTAMPTZ NOT NULL,
  expires_at TIMESTAMPTZ NOT NULL,
  closed_at TIMESTAMPTZ,
  winning_candidate_id UUID,
  resolution round_resolution,
  policy JSONB NOT NULL,
  normalization_version INTEGER NOT NULL,
  result JSONB,
  UNIQUE (schedule_kind, id),
  UNIQUE (id, normalization_version),
  CONSTRAINT consensus_rounds_normalization_version CHECK (normalization_version > 0),
  CONSTRAINT consensus_rounds_time_order CHECK (opened_at <= min_close_at AND min_close_at <= expires_at),
  CONSTRAINT consensus_rounds_close_time CHECK (
    (status = 'collecting') = (closed_at IS NULL)
  ),
  CONSTRAINT consensus_rounds_winning_candidate CHECK (
    (status = 'accepted') = (winning_candidate_id IS NOT NULL)
  ),
  CONSTRAINT consensus_rounds_status_resolution CHECK (
    CASE status
      WHEN 'collecting' THEN resolution IS NULL
      WHEN 'accepted' THEN resolution IS NOT DISTINCT FROM 'accepted'
      WHEN 'expired' THEN resolution IS NULL OR resolution = 'no_quorum'
      WHEN 'rejected' THEN resolution IS NULL OR resolution = 'rejected'
      WHEN 'cancelled' THEN resolution IS NULL OR resolution = 'cancelled'
      ELSE FALSE
    END
  )
);

CREATE UNIQUE INDEX uq_consensus_rounds_collecting
ON consensus_rounds (schedule_kind)
WHERE status = 'collecting';

CREATE INDEX idx_consensus_rounds_status_expires_at
ON consensus_rounds (status, expires_at);

CREATE INDEX idx_consensus_rounds_kind_opened_at
ON consensus_rounds (schedule_kind, opened_at DESC);
