use serde::{Deserialize, Serialize};

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub u32);
    };
}

id_type!(SnapshotId);
id_type!(EntryKey);
id_type!(ViewId);
id_type!(FileKey);
id_type!(HunkKey);
id_type!(LineId);
