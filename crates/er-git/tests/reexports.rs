use std::any::TypeId;

#[test]
fn file_status_is_er_core_s_type() {
    assert_eq!(
        TypeId::of::<er_git::FileStatus>(),
        TypeId::of::<er_core::status::FileStatus>()
    );
}
