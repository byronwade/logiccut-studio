mod children;

fn main() {
    children::stop_with_us();
    media_core::cli(media_transcript::JOBS)
}
