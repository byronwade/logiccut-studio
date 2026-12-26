fn main() {
    media_tools::files::stop_children_with_this_process();
    media_core::cli(media_tools::JOBS)
}
