use mapkit_core::assembled_track::{Length, Settings};
use mapkit_package::{assembled_track::generate,pack_bytes};
use std::collections::BTreeMap;

#[test]
fn compact_courses_reproduce_with_explicit_boundaries() {
    for (length,target) in [(Length::Short,10000i64),(Length::Medium,16000),(Length::Long,24000)] {
        for circuit in [false,true] {
            let settings=Settings {length,circuit,seed:42,..Settings::default()};
            let d=generate(&settings).unwrap();
            assert!(!d.free_roam);
            let a=d.assembled_track.as_ref().unwrap();
            assert!((a.length_cm as i64-target).abs()<target/10);
            let c=&d.courses[0].definition;
            assert_eq!(c.route.main.len(),a.pieces.len());
            assert_eq!(c.route.rails.len(),2);
            assert!(c.checkpoints.len()>3);
            assert_eq!(pack_bytes(d,BTreeMap::new()).unwrap(),pack_bytes(generate(&settings).unwrap(),BTreeMap::new()).unwrap());
        }
    }
}
