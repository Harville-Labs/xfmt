use syn::{
    Block, Expr, FieldValue, ImplItemFn, ItemFn, Member, Stmt, TraitItemFn,
    visit_mut::{self, VisitMut},
};

/// Writes a last `return a;` of a function as `a`, and the field `a: a` as `a`.
pub struct Shortened;

fn shorten(body: &mut Block) {
    if let Some(Stmt::Expr(Expr::Return(last), Some(_))) = body.stmts.last_mut()
        && last.attrs.is_empty()
        && let Some(value) = last.expr.take()
    {
        body.stmts.pop();
        body.stmts.push(Stmt::Expr(*value, None));
    }
}

impl VisitMut for Shortened {
    fn visit_item_fn_mut(&mut self, function: &mut ItemFn) {
        visit_mut::visit_item_fn_mut(self, function);
        shorten(&mut function.block);
    }

    fn visit_impl_item_fn_mut(&mut self, function: &mut ImplItemFn) {
        visit_mut::visit_impl_item_fn_mut(self, function);
        shorten(&mut function.block);
    }

    fn visit_trait_item_fn_mut(&mut self, function: &mut TraitItemFn) {
        visit_mut::visit_trait_item_fn_mut(self, function);
        if let Some(body) = &mut function.default {
            shorten(body);
        }
    }

    fn visit_field_value_mut(&mut self, field: &mut FieldValue) {
        visit_mut::visit_field_value_mut(self, field);
        if let (Member::Named(name), Expr::Path(value)) = (&field.member, &field.expr)
            && value.attrs.is_empty()
            && value.path.is_ident(name)
        {
            field.colon_token = None;
        }
    }
}
