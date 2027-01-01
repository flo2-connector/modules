//! What `graph`'s own tests open a design with: the kitchen of `tests/kitchen.yaml`, with everything a program may
//! ask for turned on.

use std::sync::LazyLock;

use crate::{Schema, Settings, Versions};

/// The kitchen's settings.
pub(crate) fn settings() -> Settings {
    static KITCHEN: LazyLock<Schema> = LazyLock::new(|| {
        let file = ("kitchen.yaml", include_str!("../tests/kitchen.yaml"));
        Schema::read(&[file], &schema::Settings::default()).expect("the kitchen reads")
    });
    Settings {
        versions: Versions::OneNumber {
            writes: 1,
            known: &[1],
        },
        widen_whole_numbers: true,
        later_times: true,
        last_writer: true,
        ..Settings::new(&KITCHEN)
    }
}
