mod candidate;
mod observation;
mod round;

pub use candidate::ScheduleCandidateRepository;
pub use observation::ScheduleObservationRepository;
pub use round::ConsensusRoundRepository;

pub trait ConsensusRepository:
  ConsensusRoundRepository + ScheduleCandidateRepository + ScheduleObservationRepository
{
}

impl<T> ConsensusRepository for T where
  T: ConsensusRoundRepository + ScheduleCandidateRepository + ScheduleObservationRepository
{
}
