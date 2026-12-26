use std::io;
use std::process::ExitCode;

use venboot::Slot;

const USAGE: &str = "\
Usage: venbootctl <option>

  -g, --get                  show the current slot and the state of both slots
  -m, --mark-as-successful   mark the current slot as successful
  -s, --set-active <a|b>     boot the given slot from now on
  -h, --help                 show this help";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let result = match args.as_slice() {
        ["-g" | "--get"] => get(),
        ["-m" | "--mark-as-successful"] => mark_as_successful(),
        ["-s" | "--set-active", slot] => match slot.parse() {
            Ok(slot) => set_active(slot),
            Err(()) => return usage_error(),
        },
        ["-h" | "--help"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => return usage_error(),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("venbootctl: {error}");
            ExitCode::FAILURE
        }
    }
}

fn usage_error() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn get() -> io::Result<()> {
    println!("current slot: {}", Slot::current()?);
    if let Some(boot_lun) = venboot::boot_lun() {
        println!("boot LUN: {boot_lun}");
    }
    println!("\nslot  active  priority  retries  successful  unbootable");
    for slot in Slot::ALL {
        let attributes = venboot::attributes(slot)?;
        println!(
            "{slot:<4}  {:<6}  {:<8}  {:<7}  {:<10}  {}",
            yes_no(attributes.active()),
            attributes.priority(),
            attributes.retries(),
            yes_no(attributes.successful()),
            yes_no(attributes.unbootable()),
        );
    }
    Ok(())
}

fn mark_as_successful() -> io::Result<()> {
    let slot = Slot::current()?;
    venboot::mark_successful(slot)?;
    println!("slot {slot} marked as successful");
    Ok(())
}

fn set_active(slot: Slot) -> io::Result<()> {
    venboot::set_active(slot)?;
    println!("slot {slot} is now active, reboot to use it");
    Ok(())
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}
