use crate::code::Code;

const NOTHING: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScopeKind {
    Module,
    Class,
    Function,
    Lambda,
    Comprehension,
    TypeParameters,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BindingKind {
    Import,
    Submodule,
    Reexport,
    Definition,
    Assignment,
    Annotation,
    Resource,
    Unpacked,
    Loop,
    Parameter,
    Other,
}

#[derive(Debug)]
pub(super) struct Scope {
    pub(super) kind: ScopeKind,
    pub(super) shows_locals: bool,
    parent: u32,
    first_binding: u32,
    last_binding: u32,
    last_reference: u32,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Binding {
    pub(super) code: Code,
    pub(super) token: u32,
    pub(super) kind: BindingKind,
    pub(super) is_guarded: bool,
    pub(super) is_overload: bool,
    pub(super) is_redefined: bool,
    scope: u32,
    block: u32,
    references_before: u32,
    first_reference_after: u32,
    next_in_scope: u32,
    /// The first binding of the same name in the same scope, which stands for the whole group.
    pub(super) leader: u32,
    outer: u32,
    last_in_group: u32,
    is_used: bool,
    is_mixed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Use {
    Code,
    Quoted,
    Possible,
    Export,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Reference {
    pub(super) code: Code,
    pub(super) offset: u32,
    pub(super) usage: Use,
    pub(super) is_guarded: bool,
    pub(super) is_defined: bool,
    skips_own_scope: bool,
    next_in_scope: u32,
}

#[derive(Debug, Default)]
pub(super) struct Names {
    pub(super) scopes: Vec<Scope>,
    pub(super) bindings: Vec<Binding>,
    pub(super) references: Vec<Reference>,
    pub(super) current: u32,
    reference_counts: Vec<u32>,
    heads: Vec<u32>,
    installed: Vec<u32>,
}

impl Names {
    pub(super) fn clear(&mut self, code_count: usize) {
        self.scopes.clear();
        self.bindings.clear();
        self.references.clear();
        self.reference_counts.clear();
        self.reference_counts.resize(code_count, 0);
        self.current = 0;
        self.open(ScopeKind::Module);
    }

    pub(super) fn open(&mut self, kind: ScopeKind) -> u32 {
        let id = narrow(self.scopes.len());
        self.scopes.push(Scope {
            kind,
            shows_locals: false,
            parent: if id == 0 { NOTHING } else { self.current },
            first_binding: NOTHING,
            last_binding: NOTHING,
            last_reference: NOTHING,
        });
        self.current = id;
        id
    }

    pub(super) fn scope(&mut self) -> &mut Scope {
        &mut self.scopes[self.current as usize]
    }

    pub(super) fn show_locals(&mut self) {
        let mut scope = self.current;
        while matches!(
            self.scopes[scope as usize].kind,
            ScopeKind::Comprehension | ScopeKind::Lambda
        ) {
            scope = self.scopes[scope as usize].parent;
        }
        self.scopes[scope as usize].shows_locals = true;
    }

    pub(super) fn is_in_class_body(&self) -> bool {
        self.scopes[self.current as usize].kind == ScopeKind::Class
    }

    pub(super) fn is_at_module_level(&self) -> bool {
        self.current == 0
    }

    pub(super) fn reference_count(&self, code: Code) -> u32 {
        let count = self.reference_counts.get(code.0 as usize);
        count.copied().unwrap_or_default()
    }

    pub(super) fn bind(&mut self, code: Code, token: usize, kind: BindingKind, block: u32) {
        self.bind_in(self.current, code, token, kind, block);
    }

    pub(super) fn bind_outside_comprehension(&mut self, code: Code, token: usize, block: u32) {
        let mut scope = self.current;
        while self.scopes[scope as usize].kind == ScopeKind::Comprehension {
            scope = self.scopes[scope as usize].parent;
        }
        self.bind_in(scope, code, token, BindingKind::Assignment, block);
    }

    pub(super) fn bind_in(
        &mut self,
        scope: u32,
        code: Code,
        token: usize,
        kind: BindingKind,
        block: u32,
    ) {
        if !code.is_python_name() {
            return;
        }
        let id = narrow(self.bindings.len());
        self.bindings.push(Binding {
            code,
            token: narrow(token),
            kind,
            is_guarded: false,
            is_overload: false,
            is_redefined: false,
            scope,
            block,
            first_reference_after: narrow(self.references.len()),
            references_before: self.reference_count(code),
            next_in_scope: NOTHING,
            leader: id,
            outer: NOTHING,
            last_in_group: id,
            is_used: false,
            is_mixed: false,
        });
        let scope = &mut self.scopes[scope as usize];
        if scope.last_binding == NOTHING {
            scope.first_binding = id;
        } else {
            self.bindings[scope.last_binding as usize].next_in_scope = id;
        }
        scope.last_binding = id;
    }

    pub(super) fn refer(&mut self, code: Code, offset: usize, usage: Use, skips_own_scope: bool) {
        self.refer_in(self.current, code, offset, usage, skips_own_scope);
    }

    pub(super) fn use_in_module(&mut self, code: Code, offset: usize) {
        self.refer_in(0, code, offset, Use::Possible, false);
    }

    fn refer_in(
        &mut self,
        scope_id: u32,
        code: Code,
        offset: usize,
        usage: Use,
        skips_own_scope: bool,
    ) {
        let index = code.0 as usize;
        if index >= self.reference_counts.len() {
            self.reference_counts.resize(index + 1, 0);
        }
        self.reference_counts[index] += 1;
        let id = narrow(self.references.len());
        let scope = &mut self.scopes[scope_id as usize];
        self.references.push(Reference {
            code,
            offset: narrow(offset),
            usage,
            is_guarded: false,
            is_defined: false,
            skips_own_scope,
            next_in_scope: scope.last_reference,
        });
        scope.last_reference = id;
    }

    pub(super) fn may_use(&mut self, code: Code, offset: usize) {
        self.refer(code, offset, Use::Possible, false);
    }

    pub(super) fn use_in_enclosing_scope(&mut self, code: Code, offset: usize) {
        self.refer(code, offset, Use::Possible, true);
    }

    pub(super) fn resolve(&mut self) {
        let codes = self.reference_counts.len();
        if self.heads.len() < codes {
            self.heads.resize(codes, NOTHING);
        }
        for id in 0..narrow(self.scopes.len()) {
            let parent = self.scopes[id as usize].parent;
            while let Some(&top) = self.installed.last()
                && top != parent
            {
                self.uninstall(top);
            }
            self.install(id);
            self.resolve_scope(id);
        }
        while let Some(&top) = self.installed.last() {
            self.uninstall(top);
        }
    }

    fn install(&mut self, scope: u32) {
        self.installed.push(scope);
        let mut id = self.scopes[scope as usize].first_binding;
        while let Some(&binding) = self.bindings.get(id as usize) {
            let code = binding.code.0 as usize;
            if code >= self.heads.len() {
                self.heads.resize(code + 1, NOTHING);
            }
            let head = self.heads[code];
            match self.bindings.get(head as usize).copied() {
                Some(leader) if leader.scope == scope => self.join_group(head, leader, id),
                _ => {
                    self.bindings[id as usize].outer = head;
                    self.heads[code] = id;
                }
            }
            id = binding.next_in_scope;
        }
    }

    fn join_group(&mut self, head: u32, leader: Binding, id: u32) {
        let previous = self.bindings[leader.last_in_group as usize];
        let binding = &mut self.bindings[id as usize];
        binding.leader = head;
        let defines =
            |kind: BindingKind| matches!(kind, BindingKind::Import | BindingKind::Definition);
        binding.is_redefined = defines(previous.kind)
            && defines(binding.kind)
            && !previous.is_overload
            && previous.block == binding.block
            && previous.references_before == binding.references_before;
        let imports =
            |kind: BindingKind| matches!(kind, BindingKind::Import | BindingKind::Submodule);
        let is_alike =
            binding.kind == leader.kind || (imports(binding.kind) && imports(leader.kind));
        let is_mixed = !is_alike || binding.is_guarded;
        let leader = &mut self.bindings[head as usize];
        leader.last_in_group = id;
        leader.is_mixed |= is_mixed;
    }

    fn uninstall(&mut self, scope: u32) {
        self.installed.pop();
        let mut id = self.scopes[scope as usize].first_binding;
        while let Some(binding) = self.bindings.get(id as usize) {
            if binding.leader == id {
                self.heads[binding.code.0 as usize] = binding.outer;
            }
            id = binding.next_in_scope;
        }
    }

    fn resolve_scope(&mut self, scope: u32) {
        let is_function = self.scopes[scope as usize].kind == ScopeKind::Function;
        let mut id = self.scopes[scope as usize].last_reference;
        while let Some(&reference) = self.references.get(id as usize) {
            let mut candidate = self.heads[reference.code.0 as usize];
            let mut is_defined = false;
            while let Some(binding) = self.bindings.get_mut(candidate as usize) {
                let is_own = binding.scope == scope;
                is_defined = true;
                let is_in_class = self.scopes[binding.scope as usize].kind == ScopeKind::Class;
                let is_hidden = if is_own {
                    reference.skips_own_scope
                } else {
                    is_in_class && is_function
                };
                binding.is_used |= !is_hidden;
                let is_later = is_own && id < binding.first_reference_after;
                if !is_hidden && !is_in_class && !is_later {
                    break;
                }
                candidate = binding.outer;
            }
            self.references[id as usize].is_defined = is_defined;
            id = reference.next_in_scope;
        }
    }

    /// The tokens that bind a name in one of some groups, given in order.
    pub(super) fn tokens_of_groups(&self, groups: &[u32]) -> Vec<usize> {
        let bindings = self.bindings.iter();
        bindings
            .filter(|binding| groups.binary_search(&binding.leader).is_ok())
            .map(|binding| binding.token as usize)
            .collect()
    }

    pub(super) fn unused(&self) -> impl Iterator<Item = (&Binding, &Scope)> {
        self.bindings.iter().enumerate().filter_map(|(id, leader)| {
            let is_leader = leader.leader as usize == id;
            let is_silent = leader.is_used || leader.is_mixed || leader.is_guarded;
            (is_leader && !is_silent).then(|| {
                let last = &self.bindings[leader.last_in_group as usize];
                (last, &self.scopes[leader.scope as usize])
            })
        })
    }
}

fn narrow(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(NOTHING)
}
