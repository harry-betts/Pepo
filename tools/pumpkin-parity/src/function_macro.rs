use pumpkin_command::snbt::SnbtParser;
use pumpkin_command::string_reader::StringReader;
use pumpkin_core::data::datapack::{instantiate_function_macro_lines, FunctionExecutionError};
use pumpkin_nbt::compound::NbtCompound;
use std::io::Write;

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|line| !line.is_empty()) {
        let mut fields = line.splitn(3, '\t');
        let mode = fields.next().expect("mode");
        let macro_line = fields.next().expect("macro line");
        let snbt = fields.next().expect("SNBT or placeholder");
        let arguments = match mode {
            "none" => None,
            "empty" => Some(NbtCompound::new()),
            "value" => {
                let mut reader = StringReader::new(snbt);
                let value = SnbtParser::parse_for_commands(&mut reader).expect("valid SNBT input");
                let mut arguments = NbtCompound::new();
                arguments.put("value", value);
                Some(arguments)
            }
            _ => panic!("unknown macro case mode: {mode}"),
        };
        let lines = vec![macro_line.to_owned()];
        match instantiate_function_macro_lines("minecraft:parity", &lines, arguments.as_ref()) {
            Ok(expanded) => writeln!(out, "{}", hex(expanded[0].as_bytes())).expect("write output"),
            Err(FunctionExecutionError::UnknownFunction(_)) => unreachable!(),
            Err(error) => {
                let (key, arguments) = error.translation();
                writeln!(out, "ERR\t{key}\t{}", arguments.join("\t")).expect("write output");
            }
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(char::from(DIGITS[usize::from(byte >> 4)]));
        result.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    result
}
