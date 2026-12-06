pub use er_agent::job_staging::*;

pub fn create() -> std::io::Result<JobStaging> {
    JobStaging::create_in(&crate::storage::storage_root().join("staging"))
}
