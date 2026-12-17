pub const FILE_SORT: &str = "file_sort";
const FILE_SORTS: [&str; 3] = ["none", "net", "total"];

pub fn accepts(key: &str, value: &str) -> bool {
    key == FILE_SORT && FILE_SORTS.contains(&value)
}
