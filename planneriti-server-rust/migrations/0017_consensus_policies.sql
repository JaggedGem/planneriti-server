CREATE TABLE consensus_policies (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  min_duration_micros BIGINT NOT NULL,
  max_duration_micros BIGINT NOT NULL,
  min_contributors BIGINT NOT NULL CHECK (min_contributors BETWEEN 1 AND 4294967295),
  min_winning_votes BIGINT NOT NULL CHECK (min_winning_votes BETWEEN 1 AND 4294967295),
  min_agreement_bps SMALLINT NOT NULL CHECK (min_agreement_bps BETWEEN 1 AND 10000),
  CONSTRAINT consensus_policies_duration_order CHECK (
    0 <= min_duration_micros AND min_duration_micros <= max_duration_micros
  ),
  CONSTRAINT consensus_policies_settings_key UNIQUE (
    min_duration_micros, max_duration_micros, min_contributors,
    min_winning_votes, min_agreement_bps
  )
);

ALTER TABLE consensus_rounds ADD COLUMN policy_id BIGINT;

-- No JSON format was enforced for legacy policies. Refuse to drop unrecognized settings.
DO $$
BEGIN
  IF EXISTS (
    SELECT 1 FROM consensus_rounds
    WHERE CASE
      WHEN jsonb_typeof(policy) = 'object' THEN policy - ARRAY[
        'min_duration', 'max_duration', 'min_contributors', 'min_winning_votes', 'min_agreement_bps'
      ] <> '{}'::jsonb
      ELSE TRUE
    END
  ) THEN
    RAISE EXCEPTION 'Cannot migrate consensus rounds with unrecognized policy JSON';
  END IF;
END;
$$;

-- Recover elapsed durations from the deadlines that applied to each legacy round.
WITH legacy_policies AS (
  SELECT id AS round_id,
    (EXTRACT(EPOCH FROM (min_close_at - opened_at)) * 1000000)::BIGINT AS min_duration_micros,
    (EXTRACT(EPOCH FROM (expires_at - opened_at)) * 1000000)::BIGINT AS max_duration_micros,
    (policy->>'min_contributors')::BIGINT AS min_contributors,
    (policy->>'min_winning_votes')::BIGINT AS min_winning_votes,
    (policy->>'min_agreement_bps')::SMALLINT AS min_agreement_bps
  FROM consensus_rounds
), inserted_policies AS (
  INSERT INTO consensus_policies (
    min_duration_micros, max_duration_micros, min_contributors, min_winning_votes, min_agreement_bps
  )
  SELECT DISTINCT
    min_duration_micros, max_duration_micros, min_contributors, min_winning_votes, min_agreement_bps
  FROM legacy_policies
  RETURNING id, min_duration_micros, max_duration_micros,
    min_contributors, min_winning_votes, min_agreement_bps
)
UPDATE consensus_rounds AS rounds
SET policy_id = policies.id
FROM legacy_policies AS legacy
JOIN inserted_policies AS policies USING (
  min_duration_micros, max_duration_micros, min_contributors, min_winning_votes, min_agreement_bps
)
WHERE rounds.id = legacy.round_id;

ALTER TABLE consensus_rounds
  ALTER COLUMN policy_id SET NOT NULL,
  ADD CONSTRAINT consensus_rounds_policy_fk
    FOREIGN KEY (policy_id) REFERENCES consensus_policies (id),
  DROP COLUMN policy;

CREATE INDEX idx_consensus_rounds_policy_id ON consensus_rounds (policy_id);

CREATE FUNCTION reject_consensus_policy_update() RETURNS TRIGGER
LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'Consensus policies are immutable' USING ERRCODE = '55000';
END;
$$;

CREATE TRIGGER consensus_policies_immutable
BEFORE UPDATE ON consensus_policies
FOR EACH ROW EXECUTE FUNCTION reject_consensus_policy_update();

CREATE TRIGGER consensus_rounds_policy_immutable
BEFORE UPDATE OF policy_id ON consensus_rounds
FOR EACH ROW WHEN (OLD.policy_id IS DISTINCT FROM NEW.policy_id)
EXECUTE FUNCTION reject_consensus_policy_update();
