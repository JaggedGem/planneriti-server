CREATE TABLE reputation_events (
  id UUID PRIMARY KEY,
  contributor_id UUID NOT NULL REFERENCES contributors (id),
  round_id UUID REFERENCES consensus_rounds (id),
  kind reputation_event_kind NOT NULL,
  previous_reputation SMALLINT NOT NULL,
  delta SMALLINT NOT NULL,
  new_reputation SMALLINT NOT NULL,
  reason TEXT,
  created_at TIMESTAMPTZ NOT NULL,
  created_by UUID,
  CONSTRAINT reputation_events_previous_range CHECK (previous_reputation BETWEEN 0 AND 100),
  CONSTRAINT reputation_events_new_range CHECK (new_reputation BETWEEN 0 AND 100),
  CONSTRAINT reputation_events_effective_delta CHECK (
    new_reputation = previous_reputation::INTEGER + delta
  ),
  CONSTRAINT reputation_events_kind_requires_round CHECK (
    kind = 'administrative_adjustment' OR round_id IS NOT NULL
  )
);

CREATE UNIQUE INDEX uq_reputation_consensus_reward
ON reputation_events (contributor_id, round_id)
WHERE kind = 'consensus_agreement';

CREATE INDEX idx_reputation_events_contributor_created_at
ON reputation_events (contributor_id, created_at DESC);

CREATE INDEX idx_reputation_events_round_id ON reputation_events (round_id);
