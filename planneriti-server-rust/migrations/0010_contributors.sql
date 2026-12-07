CREATE TABLE contributors (
  id UUID PRIMARY KEY,
  public_key BYTEA NOT NULL UNIQUE,
  status contributor_status NOT NULL,
  suspended_until TIMESTAMPTZ,
  status_reason TEXT,
  reputation SMALLINT NOT NULL,
  attestation_status attestation_status NOT NULL,
  attested_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL,
  last_seen_at TIMESTAMPTZ NOT NULL,
  CONSTRAINT contributors_public_key_length CHECK (octet_length(public_key) = 32),
  CONSTRAINT contributors_reputation_range CHECK (reputation BETWEEN 0 AND 100),
  CONSTRAINT contributors_suspension_time CHECK (
    (status = 'suspended') = (suspended_until IS NOT NULL)
  ),
  CONSTRAINT contributors_verified_attestation CHECK (
    attestation_status <> 'verified' OR attested_at IS NOT NULL
  )
);

CREATE INDEX idx_contributors_status ON contributors (status);
CREATE INDEX idx_contributors_created_at ON contributors (created_at);
CREATE INDEX idx_contributors_last_seen_at ON contributors (last_seen_at);
