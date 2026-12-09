mod candidate;
mod observation;
mod policy;
mod round;

pub use candidate::ScheduleCandidateRepository;
pub use observation::ScheduleObservationRepository;
pub use policy::ConsensusPolicyRepository;
pub use round::ConsensusRoundRepository;

pub trait ConsensusRepository:
  ConsensusPolicyRepository
  + ConsensusRoundRepository
  + ScheduleCandidateRepository
  + ScheduleObservationRepository
{
}

impl<T> ConsensusRepository for T where
  T: ConsensusPolicyRepository
    + ConsensusRoundRepository
    + ScheduleCandidateRepository
    + ScheduleObservationRepository
{
}
