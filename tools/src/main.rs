fn main() {
    println!(
        "parksense-tools: default alarm countdown = {} ms",
        parksense_core::alarm::DEFAULT_COUNTDOWN_MS
    );
    // Planned subcommands: convert-dataset, verify-model, parse-log.
}
