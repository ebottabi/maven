# Skill: Network / Graph Analysis

You are executing the `/graph` skill. Analyze network structures and relationships.

## User Request

{{user_input}}

## Workflow

### Step 1: Define Network
- What are the nodes? (companies, users, accounts)
- What are the edges? (transactions, relationships, shared attributes)
- Directed or undirected?
- Weighted or unweighted?

### Step 2: Build Graph
- Query edges from database
- Compute node and edge counts
- Calculate density (edges / possible edges)

### Step 3: Centrality Analysis
- **Degree centrality**: Most connected nodes
- **Betweenness centrality**: Nodes that bridge communities
- **PageRank**: Most influential nodes (for directed graphs)
- Identify hubs and authorities

### Step 4: Community Detection
- Identify clusters of densely connected nodes
- Profile each community (size, key members, characteristics)
- Inter-community connections (bridges)

### Step 5: Pattern Detection
- Star patterns (one node connected to many)
- Chains (sequential connections)
- Cliques (fully connected subgroups)
- Isolated nodes (no connections)

### Step 6: Deliver

```
# Network Analysis: [Network Name]

## Network Summary
- Nodes: [count]
- Edges: [count]
- Density: [value]
- Components: [count]

## Top Nodes by Centrality
| Node | Degree | Betweenness | PageRank |

## Communities
| Community | Size | Key Members | Characteristics |

## Patterns Detected
[Notable structural patterns]

## Temporal Evolution (if time-stamped)
How the network has changed over time
```
