fn main() {
    media_deliver::children::stop_with_us();
    media_core::cli(media_deliver::JOBS)
}
