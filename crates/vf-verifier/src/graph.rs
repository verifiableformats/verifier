//! Graphs a pack declares over the nodes of a file, and what each node reaches.

use std::collections::BTreeSet;
use std::sync::Arc;

use cel::{Context, Value};

use crate::expr::{Expr, to_cel};
use crate::rule::Pattern;

/// A graph over the nodes a pattern selects. A node points to others by key, or by position when there is no key.
#[derive(Clone, Debug)]
pub(crate) struct Graph {
    pub name: String,
    pub nodes: Pattern,
    pub key: Option<Expr>,
    pub edges: Expr,
}

impl Graph {
    /// For each node, by position, the sorted positions of every node it reaches through one edge or more.
    pub fn evaluate(&self, context: &Context<'_, '_>, root: &serde_json::Value) -> Result<Value, String> {
        let nodes = self.nodes.select(root);
        let mut keys = Vec::new();
        let mut direct = Vec::with_capacity(nodes.len());
        for (at, node) in nodes.iter().enumerate() {
            let mut scope = context.new_inner_scope();
            scope.add_variable_from_value("self", to_cel(node.value));
            scope.add_variable_from_value("index", Value::Int(position(at)));
            if let Some(key) = &self.key {
                keys.push(
                    key.eval(&scope)
                        .map_err(|error| format!("key of {}: {error}", node.pointer))?,
                );
            }
            let edges = self
                .edges
                .eval(&scope)
                .map_err(|error| format!("edges of {}: {error}", node.pointer))?;
            let Value::List(edges) = edges else {
                return Err(format!("edges of {} are not a list", node.pointer));
            };
            direct.push(edges.iter().cloned().collect::<Vec<_>>());
        }
        let count = nodes.len();
        let direct: Vec<Vec<usize>> = direct
            .into_iter()
            .map(|edges| {
                edges
                    .iter()
                    .filter_map(|edge| {
                        if self.key.is_some() {
                            keys.iter().position(|key| key == edge)
                        } else if let Value::Int(at) = edge {
                            usize::try_from(*at).ok().filter(|at| *at < count)
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .collect();
        let reach = reach(&direct);
        let lists = reach
            .into_iter()
            .map(|reached| {
                Value::List(Arc::new(
                    reached.into_iter().map(|at| Value::Int(position(at))).collect(),
                ))
            })
            .collect();
        Ok(Value::List(Arc::new(lists)))
    }
}

fn position(at: usize) -> i64 {
    i64::try_from(at).unwrap_or(i64::MAX)
}

/// The transitive closure of a graph given by its direct edges: for each node, every node it reaches through one
/// edge or more, sorted. A node on a cycle reaches itself.
pub(crate) fn reach(direct: &[Vec<usize>]) -> Vec<BTreeSet<usize>> {
    direct
        .iter()
        .map(|start| {
            let mut seen = BTreeSet::new();
            let mut stack: Vec<usize> = start.clone();
            while let Some(node) = stack.pop() {
                if seen.insert(node) {
                    stack.extend(direct[node].iter().copied());
                }
            }
            seen
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sets(lists: &[&[usize]]) -> Vec<BTreeSet<usize>> {
        lists.iter().map(|list| list.iter().copied().collect()).collect()
    }

    #[test]
    fn reach_is_transitive() {
        let direct = vec![vec![], vec![0], vec![1], vec![2, 0]];
        assert_eq!(reach(&direct), sets(&[&[], &[0], &[0, 1], &[0, 1, 2]]));
    }

    #[test]
    fn a_node_on_a_cycle_reaches_itself() {
        let direct = vec![vec![1], vec![2], vec![0], vec![]];
        assert_eq!(reach(&direct), sets(&[&[0, 1, 2], &[0, 1, 2], &[0, 1, 2], &[]]));
    }
}
