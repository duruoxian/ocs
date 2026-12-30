mod cli;

fn main() {
    let code = match cli::run() {
        Ok(code) => code,
        Err(e)
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::BrokenPipe) =>
        {
            0
        }
        Err(e) => {
            eprintln!("ocs: {e:#}");
            1
        }
    };
    std::process::exit(code);
}
