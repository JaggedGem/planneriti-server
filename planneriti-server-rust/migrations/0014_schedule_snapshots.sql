CREATE TABLE schedule_snapshots (
  id UUID PRIMARY KEY,
  schedule_kind schedule_kind NOT NULL,
  round_id UUID,
  candidate_id UUID,
  content_hash BYTEA NOT NULL,
  normalization_version INTEGER NOT NULL,
  payload JSONB NOT NULL,
  source snapshot_source NOT NULL,
  created_at TIMESTAMPTZ NOT NULL,
  verified_by UUID,
  UNIQUE (schedule_kind, id),
  CONSTRAINT schedule_snapshots_kind_round_fk
    FOREIGN KEY (schedule_kind, round_id) REFERENCES consensus_rounds (schedule_kind, id),
  CONSTRAINT schedule_snapshots_round_candidate_fk
    FOREIGN KEY (round_id, candidate_id) REFERENCES schedule_candidates (round_id, id),
  CONSTRAINT schedule_snapshots_candidate_requires_round CHECK (
    candidate_id IS NULL OR round_id IS NOT NULL
  ),
  CONSTRAINT schedule_snapshots_source_provenance CHECK (
    CASE source
      WHEN 'consensus' THEN round_id IS NOT NULL AND candidate_id IS NOT NULL
      WHEN 'admin_verified' THEN verified_by IS NOT NULL
      ELSE FALSE
    END
  ),
  CONSTRAINT schedule_snapshots_content_hash_length CHECK (octet_length(content_hash) = 32),
  CONSTRAINT schedule_snapshots_normalization_version CHECK (normalization_version > 0)
);

CREATE INDEX idx_schedule_snapshots_kind_created_at
ON schedule_snapshots (schedule_kind, created_at DESC);

CREATE INDEX idx_schedule_snapshots_kind_version_hash
ON schedule_snapshots (schedule_kind, normalization_version, content_hash);

CREATE FUNCTION reject_schedule_snapshot_update() RETURNS TRIGGER
LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'Schedule snapshots are immutable' USING ERRCODE = '55000';
END;
$$;

CREATE TRIGGER schedule_snapshots_immutable
BEFORE UPDATE ON schedule_snapshots
FOR EACH ROW EXECUTE FUNCTION reject_schedule_snapshot_update();
