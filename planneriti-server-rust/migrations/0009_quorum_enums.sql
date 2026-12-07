CREATE TYPE contributor_status AS ENUM ('active', 'suspended', 'blocked');
CREATE TYPE attestation_status AS ENUM ('verified', 'unverified');
CREATE TYPE schedule_kind AS ENUM ('exam', 'thesis');
CREATE TYPE consensus_round_status AS ENUM (
  'collecting',
  'accepted',
  'expired',
  'rejected',
  'cancelled'
);
CREATE TYPE round_resolution AS ENUM ('accepted', 'no_quorum', 'rejected', 'cancelled');
CREATE TYPE snapshot_source AS ENUM ('consensus', 'admin_verified');
CREATE TYPE publication_reason AS ENUM (
  'initial_publication',
  'consensus_accepted',
  'admin_override',
  'admin_correction',
  'rollback'
);
CREATE TYPE reputation_event_kind AS ENUM (
  'consensus_agreement',
  'consensus_disagreement',
  'malicious_submission',
  'administrative_adjustment'
);
