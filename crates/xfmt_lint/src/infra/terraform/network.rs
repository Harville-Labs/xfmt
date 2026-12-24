use crate::{Finding, Rule, token::Token};

const INGRESS: &str = "This opens the port to the whole internet. Name the address ranges or the security group that need it.";
const DATABASE: &str = "This gives the database a public address. Set it to `false`, and connect from inside the network.";
const LONGEST_BLOCK: usize = 256;
const WEB: &[u32] = &[80, 443];

pub(super) fn check(source: &[u8], tokens: &[Token], findings: &mut Vec<Finding>) {
    let text = |index: usize| {
        tokens
            .get(index)
            .map_or(&b""[..], |token| token.text(source))
    };
    for (index, token) in tokens.iter().enumerate() {
        if !token.starts_line() {
            continue;
        }
        match text(index) {
            b"publicly_accessible" if text(index + 1) == b"=" && text(index + 2) == b"true" => {
                findings.push(Finding::new(Rule::PublicAccess, token.start(), DATABASE));
            }
            b"ingress" if text(index + 1) == b"{" => {
                check_rule(source, &tokens[index + 1..], true, findings);
            }
            b"resource" if text(index + 1) == b"\"aws_security_group_rule\"" => {
                check_rule(
                    source,
                    tokens.get(index + 3..).unwrap_or_default(),
                    false,
                    findings,
                );
            }
            b"resource" if text(index + 1) == b"\"aws_vpc_security_group_ingress_rule\"" => {
                check_rule(
                    source,
                    tokens.get(index + 3..).unwrap_or_default(),
                    true,
                    findings,
                );
            }
            _ => {}
        }
    }
}

/// Checks the block that opens at the first token.
fn check_rule(source: &[u8], tokens: &[Token], is_ingress: bool, findings: &mut Vec<Finding>) {
    let mut is_ingress = is_ingress;
    let mut is_icmp = false;
    let mut world = None;
    let mut ports = [None, None];
    let mut depth = 0usize;
    for (index, token) in tokens.iter().take(LONGEST_BLOCK).enumerate() {
        depth += usize::from(token.code().opens());
        depth = depth.saturating_sub(usize::from(token.code().closes()));
        if depth == 0 {
            break;
        }
        let value = tokens
            .get(index + 2)
            .map_or(&b""[..], |token| token.text(source));
        match token.text(source) {
            b"type" => is_ingress |= value == b"\"ingress\"",
            b"protocol" | b"ip_protocol" => is_icmp = value.starts_with(b"\"icmp"),
            b"from_port" => ports[0] = port(value),
            b"to_port" => ports[1] = port(value),
            b"\"0.0.0.0/0\"" | b"\"::/0\"" => world = world.or(Some(token.start())),
            _ => {}
        }
    }
    let [Some(from), Some(to)] = ports else {
        return;
    };
    let is_web = from == to && WEB.contains(&from);
    if let Some(world) = world.filter(|_| is_ingress && !is_icmp && !is_web) {
        findings.push(Finding::new(Rule::PublicAccess, world, INGRESS));
    }
}

fn port(value: &[u8]) -> Option<u32> {
    std::str::from_utf8(value).ok()?.parse().ok()
}
