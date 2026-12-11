-- Existing policies had no established supporter requirement.
ALTER TABLE consensus_policies
  ADD COLUMN min_established_supporters BIGINT NOT NULL DEFAULT 0
    CHECK (min_established_supporters BETWEEN 0 AND 4294967295);

ALTER TABLE consensus_policies
  DROP CONSTRAINT consensus_policies_settings_key,
  ADD CONSTRAINT consensus_policies_settings_key UNIQUE (
    min_duration_micros, max_duration_micros, min_contributors, min_winning_votes,
    min_agreement_bps, min_established_supporters
  );
