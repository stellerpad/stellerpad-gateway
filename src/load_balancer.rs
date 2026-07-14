use crate::config::RoutingStrategy;
use crate::gateway::UpstreamNode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

pub struct LoadBalancer {
    pub strategy: RoutingStrategy,
    rr_index: AtomicUsize,
}

impl LoadBalancer {
    pub fn new(strategy: RoutingStrategy) -> Self {
        Self {
            strategy,
            rr_index: AtomicUsize::new(0),
        }
    }

    pub fn select<'a>(&self, nodes: &'a [Arc<UpstreamNode>]) -> Option<&'a Arc<UpstreamNode>> {
        let healthy_nodes: Vec<&Arc<UpstreamNode>> = nodes
            .iter()
            .filter(|node| node.is_healthy.load(Ordering::Acquire))
            .collect();

        if healthy_nodes.is_empty() {
            // Strictly return None if no nodes are healthy
            return None;
        }

        match self.strategy {
            RoutingStrategy::RoundRobin => {
                let idx = self.rr_index.fetch_add(1, Ordering::Relaxed) % healthy_nodes.len();
                Some(healthy_nodes[idx])
            }
            RoutingStrategy::LowestLatency => {
                healthy_nodes
                    .into_iter()
                    .min_by_key(|node| node.latency_ms.load(Ordering::Acquire))
            }
            RoutingStrategy::Failover => {
                // Return the first healthy node in config order
                Some(healthy_nodes[0])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RoutingStrategy;
    use reqwest::Url;

    fn create_mock_nodes() -> Vec<Arc<UpstreamNode>> {
        vec![
            Arc::new(UpstreamNode::new(
                "node1".to_string(),
                Url::parse("http://127.0.0.1:8081").unwrap(),
            )),
            Arc::new(UpstreamNode::new(
                "node2".to_string(),
                Url::parse("http://127.0.0.1:8082").unwrap(),
            )),
            Arc::new(UpstreamNode::new(
                "node3".to_string(),
                Url::parse("http://127.0.0.1:8083").unwrap(),
            )),
        ]
    }

    #[test]
    fn test_failover_strategy() {
        let nodes = create_mock_nodes();
        let lb = LoadBalancer::new(RoutingStrategy::Failover);

        // All healthy: should return first (node1)
        assert_eq!(lb.select(&nodes).unwrap().name, "node1");

        // Mark node1 unhealthy: should return next healthy (node2)
        nodes[0].mark_unhealthy();
        assert_eq!(lb.select(&nodes).unwrap().name, "node2");

        // Mark node2 unhealthy: should return node3
        nodes[1].mark_unhealthy();
        assert_eq!(lb.select(&nodes).unwrap().name, "node3");

        // Mark all unhealthy: should return None
        nodes[2].mark_unhealthy();
        assert!(lb.select(&nodes).is_none());
    }

    #[test]
    fn test_round_robin_strategy() {
        let nodes = create_mock_nodes();
        let lb = LoadBalancer::new(RoutingStrategy::RoundRobin);

        // Sequence of selections should distribute round robin
        assert_eq!(lb.select(&nodes).unwrap().name, "node1");
        assert_eq!(lb.select(&nodes).unwrap().name, "node2");
        assert_eq!(lb.select(&nodes).unwrap().name, "node3");
        assert_eq!(lb.select(&nodes).unwrap().name, "node1");

        // Mark node2 unhealthy: should skip node2
        nodes[1].mark_unhealthy();
        assert_eq!(lb.select(&nodes).unwrap().name, "node1");
        assert_eq!(lb.select(&nodes).unwrap().name, "node3");
        assert_eq!(lb.select(&nodes).unwrap().name, "node1");
    }

    #[test]
    fn test_lowest_latency_strategy() {
        let nodes = create_mock_nodes();
        let lb = LoadBalancer::new(RoutingStrategy::LowestLatency);

        // Default latency is u64::MAX. Let's explicitly set latency
        nodes[0].mark_healthy(150); // node1 = 150ms
        nodes[1].mark_healthy(50);  // node2 = 50ms (lowest)
        nodes[2].mark_healthy(250); // node3 = 250ms

        assert_eq!(lb.select(&nodes).unwrap().name, "node2");

        // Change latency
        nodes[2].mark_healthy(20);  // node3 = 20ms (new lowest)
        assert_eq!(lb.select(&nodes).unwrap().name, "node3");

        // Mark node3 unhealthy: should select next lowest (node2)
        nodes[2].mark_unhealthy();
        assert_eq!(lb.select(&nodes).unwrap().name, "node2");
    }
}
