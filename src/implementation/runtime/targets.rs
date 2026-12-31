use super::*;

pub(super) fn expression_target(expr: &Expr) -> Result<Target, RuntimeError> {
    target_from_expression(expr)
        .ok_or_else(|| runtime_error("a ref parameter requires a writable value"))
}

pub(in crate::implementation) fn target_root_name(target: &Target) -> Option<&str> {
    match target {
        Target::Variable(name) | Target::Index(name, _) => Some(name),
        Target::Field(base, _) | Target::NestedIndex(base, _) => target_root_name(base),
    }
}

pub(in crate::implementation) fn target_from_expression(expression: &Expr) -> Option<Target> {
    match expression {
        Expr::Variable(name) => Some(Target::Variable(name.clone())),
        Expr::Index(name, indices) => Some(Target::Index(name.clone(), indices.clone())),
        Expr::Field(base, field) => Some(Target::Field(
            Box::new(target_from_expression(base)?),
            field.clone(),
        )),
        Expr::NestedIndex(base, indices) => Some(Target::NestedIndex(
            Box::new(target_from_expression(base)?),
            indices.clone(),
        )),
        _ => None,
    }
}

pub(in crate::implementation) fn type_of_target(
    target: &Target,
    variables: &HashMap<String, TypeSpec>,
) -> Option<TypeSpec> {
    type_of_target_with(target, &|name| variables.get(name).cloned())
}

pub(in crate::implementation) fn type_of_target_with(
    target: &Target,
    lookup: &impl Fn(&str) -> Option<TypeSpec>,
) -> Option<TypeSpec> {
    match target {
        Target::Variable(name) => lookup(name),
        Target::Index(name, indices) => indexed_type(lookup(name)?, indices.len()),
        Target::Field(base, field) => match type_of_target_with(base, lookup)? {
            TypeSpec::Record(fields) => fields
                .into_iter()
                .find(|(name, _)| name == field)
                .map(|(_, field_type)| field_type),
            _ => None,
        },
        Target::NestedIndex(base, indices) => {
            indexed_type(type_of_target_with(base, lookup)?, indices.len())
        }
    }
}

pub(in crate::implementation) fn indexed_type(
    type_spec: TypeSpec,
    dimensions: usize,
) -> Option<TypeSpec> {
    match type_spec {
        TypeSpec::Array(shape, element) if dimensions > 0 && dimensions <= shape.len() => {
            if dimensions == shape.len() {
                Some(*element)
            } else {
                Some(TypeSpec::Array(shape[dimensions..].to_vec(), element))
            }
        }
        TypeSpec::String if dimensions == 1 => Some(TypeSpec::String),
        _ => None,
    }
}
