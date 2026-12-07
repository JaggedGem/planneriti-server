CREATE TABLE schedule_candidates (
  id UUID PRIMARY KEY,
  round_id UUID NOT NULL,
  content_hash BYTEA NOT NULL,
  normalization_version INTEGER NOT NULL,
  payload JSONB NOT NULL,
  entry_count INTEGER NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  UNIQUE (round_id, content_hash),
  UNIQUE (round_id, id),
  CONSTRAINT schedule_candidates_round_version_fk
    FOREIGN KEY (round_id, normalization_version)
    REFERENCES consensus_rounds (id, normalization_version),
  CONSTRAINT schedule_candidates_content_hash_length CHECK (octet_length(content_hash) = 32),
  CONSTRAINT schedule_candidates_entry_count CHECK (entry_count >= 0),
  CONSTRAINT schedule_candidates_normalization_version CHECK (normalization_version > 0)
);

ALTER TABLE consensus_rounds
  ADD CONSTRAINT consensus_rounds_winning_candidate_fk
  FOREIGN KEY (id, winning_candidate_id)
  REFERENCES schedule_candidates (round_id, id);
