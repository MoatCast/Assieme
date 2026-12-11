//! The shipped `asm` program: `asm brain …` runs the brain, `asm hook …`, `asm askhook`, `asm mcp` and `asm cli …`
//! are the brain's other commands, anything else is the core's. The hooks run before anything else is set up: they
//! must start in under 20 ms. This is the binary that ships: the app bundle installs it as `assieme-core`. The core
//! crate's own `assieme-core` binary exists only for that crate's tests.
fn main() {
    if let Some(code) = brain_commands(std::env::args_os().skip(1).collect()) {
        std::process::exit(code);
    }
    std::process::exit(assieme_core::cli::main());
}

fn brain_commands(args: Vec<std::ffi::OsString>) -> Option<i32> {
    let words =
        |from: usize| -> Vec<String> { args[from..].iter().map(|a| a.to_string_lossy().into_owned()).collect() };
    Some(match args.first()?.to_str()? {
        "brain" => assieme_brain::run(args[1..].to_vec()),
        "hook" => assieme_brain::hook::main(&words(1)),
        "askhook" => assieme_brain::askhook::main(),
        "mcp" => assieme_brain::mcpserver::main(),
        "cli" => assieme_brain::cli::main(words(1)),
        "shim" => assieme_brain::quiet::shim_main(&words(1), None, None),
        _ => return None,
    })
}
