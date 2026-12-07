CREATE TABLE schedule_observations (
  id UUID PRIMARY KEY,
  round_id UUID NOT NULL,
  candidate_id UUID NOT NULL,
  contributor_id UUID NOT NULL REFERENCES contributors (id),
  request_id UUID NOT NULL,
  request_hash BYTEA NOT NULL,
  voting_weight SMALLINT NOT NULL,
  is_established BOOLEAN NOT NULL,
  observed_at TIMESTAMPTZ NOT NULL,
  submitted_at TIMESTAMPTZ NOT NULL,
  invalidated_at TIMESTAMPTZ,
  invalidation_reason TEXT,
  UNIQUE (round_id, contributor_id),
  UNIQUE (contributor_id, request_id),
  CONSTRAINT schedule_observations_round_candidate_fk
    FOREIGN KEY (round_id, candidate_id) REFERENCES schedule_candidates (round_id, id),
  CONSTRAINT schedule_observations_request_hash_length CHECK (octet_length(request_hash) = 32),
  CONSTRAINT schedule_observations_voting_weight CHECK (voting_weight >= 0)
);

CREATE INDEX idx_schedule_observations_round_candidate
ON schedule_observations (round_id, candidate_id);

CREATE INDEX idx_schedule_observations_contributor_submitted_at
ON schedule_observations (contributor_id, submitted_at DESC);

CREATE INDEX idx_observations_valid
ON schedule_observations (round_id, candidate_id)
WHERE invalidated_at IS NULL;
