use crate::{
    Rule,
    code::{Code, word},
};

use super::{Language, Scan};

const PYTHON: &str = "This accepts any certificate, so anyone on the network can read and change the traffic. Drop it. For a private certificate authority, pass `verify=\"ca.pem\"` or call `ssl.create_default_context(cafile=\"ca.pem\")`.";
const NODE: &str = "This accepts any certificate, so anyone on the network can read and change the traffic. Drop it. For a private certificate authority, pass `ca`, or set `NODE_EXTRA_CA_CERTS`.";
const RUST: &str = "This accepts any certificate, so anyone on the network can read and change the traffic. Drop it. For a private certificate authority, use `add_root_certificate(...)`.";
const C: &str = "This accepts any certificate, so anyone on the network can read and change the traffic. Drop it. For a private certificate authority, set `CURLOPT_CAINFO`.";
const CLIENTS: &[&[u8]] = &[b"requests", b"httpx"];
const REQUESTS: &[&[u8]] = &[
    b"get", b"post", b"put", b"patch", b"delete", b"head", b"options", b"request", b"stream",
];

impl Scan<'_> {
    pub(super) fn check_tls(&mut self, index: usize, code: Code) {
        let (is_off, message) = match self.language {
            Language::Python => (self.is_off_in_python(index, code), PYTHON),
            Language::TypeScript => (self.is_off_in_node(index, code), NODE),
            Language::Rust => {
                let is_option = matches!(
                    code,
                    word::ACCEPT_INVALID_CERTS | word::ACCEPT_INVALID_HOSTNAMES
                );
                let is_on = self.previous(index).is(b'.')
                    && self.code(index + 1).is(b'(')
                    && self.code(index + 2) == word::LOWER_TRUE;
                (is_option && is_on, RUST)
            }
            Language::C => {
                let is_option = matches!(code, word::CURL_VERIFY_PEER | word::CURL_VERIFY_HOST);
                let is_zero = self.code(index + 1).is(b',')
                    && matches!(self.text(index + 2), b"0" | b"0L" | b"false" | b"FALSE");
                (is_option && is_zero, C)
            }
        };
        if is_off {
            self.report(Rule::UnverifiedTls, index, message);
        }
    }

    fn is_off_in_python(&self, index: usize, code: Code) -> bool {
        match code {
            word::VERIFY if self.is_set(index, word::FALSE) => {
                if self.previous(index).is(b'.') {
                    let owner = self.text(index.saturating_sub(2)).to_ascii_lowercase();
                    return owner.ends_with(b"session") || owner.ends_with(b"client");
                }
                self.enclosing(index)
                    .is_some_and(|open| self.sends_request(open))
            }
            word::UNVERIFIED_CONTEXT => {
                self.is_in(index, &[b"ssl"])
                    && !self.is_conditional(index)
                    && (self.code(index + 1).is(b'(') || self.previous(index - 2).is(b'='))
            }
            word::VERIFY_MODE => {
                self.previous(index).is(b'.')
                    && self.text(index.saturating_sub(2)) != b"self"
                    && !self.is_conditional(index)
                    && self.code(index + 1).is(b'=')
                    && self.code(index + 2 + usize::from(self.code(index + 3).is(b'.')) * 2)
                        == word::CERT_NONE
            }
            _ => false,
        }
    }

    fn sends_request(&self, open: usize) -> bool {
        if open < 3 || !self.code(open).is(b'(') || !self.code(open - 2).is(b'.') {
            return false;
        }
        let owner = self.text(open - 3);
        let method = self.text(open - 1);
        let lowered = owner.to_ascii_lowercase();
        let is_owned = lowered.ends_with(b"session") || lowered.ends_with(b"client");
        CLIENTS.contains(&owner) || (is_owned && REQUESTS.contains(&method))
    }

    fn is_off_in_node(&self, index: usize, code: Code) -> bool {
        match code {
            word::REJECT_UNAUTHORIZED => {
                let is_option = self.code(index + 1).is(b':')
                    || (self.code(index + 1).is(b'=')
                        && self.previous(index).is(b'.')
                        && !self.is_conditional(index));
                is_option && self.code(index + 2) == word::LOWER_FALSE
            }
            word::NODE_TLS => {
                self.code(index + 1).is_any(b"=:")
                    && (self.literal(index + 2) == Some(b"0") || self.text(index + 2) == b"0")
            }
            _ => false,
        }
    }
}
