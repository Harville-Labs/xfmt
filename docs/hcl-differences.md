# Where xfmt's Terraform and HCL formatting differs from terraform fmt's

xfmt writes what `terraform fmt` writes, apart from the cases below, and `terraform fmt -check`
accepts the result. The numbers come from `scripts/oracle_infra.py` on 390 files from 43 public
repositories and some projects, compared with Terraform 1.16.0. With the first difference turned
off, xfmt writes the same text for all of them. With it, 321 are the same.

Blocks are indented by two spaces unless `indent-width` says otherwise. xfmt never sorts anything.

## Blank lines and spaces at the ends go

xfmt removes blank lines at the start and the end of a file, spaces at the end of a comment, and
extra blank lines. It ends the file with a line break. `terraform fmt` leaves all of them.

## Old spellings change only in Terraform files

In `.tf`, `.tfvars` and `.tftest.hcl` files, xfmt makes the same replacements as `terraform fmt`:
`"${var.a}"` becomes `var.a`, `type = "string"` becomes `type = string`, and `list` becomes
`list(any)`. In other `.hcl` files, such as `docker-bake.hcl`, only the layout changes, because
another program may read them differently.

## Two rare values

- `"${"${var.a}"}"` becomes `var.a` in one run. `terraform fmt` needs two.
- `"${(a) +` with the rest on the next line gets parentheses around the whole value. Without them,
  as `terraform fmt` writes it, Terraform can't read the file any more.

## What xfmt never rewrites

- the text of a heredoc or a string
- `.terraform.lock.hcl`, which Terraform writes, and everything in `.terraform` and
  `.terragrunt-cache`
- templates such as `.tf.tmpl` and `.hcl.j2`
- anything it can't read. xfmt says where and why.
