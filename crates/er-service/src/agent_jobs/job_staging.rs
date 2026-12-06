pub use er_agent::job_staging::JobStaging;

pub fn create() -> std::io::Result<JobStaging> {
    JobStaging::create_in(&er_store::root::storage_root().join("staging"))
}
