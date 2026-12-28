use std::any::TypeId;

fn is_store_artifact<T: er_store::Artifact>() {}

#[test]
fn the_slot_ids_are_er_core_s_types() {
    assert_eq!(
        TypeId::of::<er_store::ExpertId>(),
        TypeId::of::<er_core::slot::ExpertId>()
    );
    assert_eq!(
        TypeId::of::<er_store::DiagramId>(),
        TypeId::of::<er_core::slot::DiagramId>()
    );
}

#[test]
fn artifact_is_er_core_s_trait() {
    is_store_artifact::<er_core::tabs_record::TabsFile>();
}
