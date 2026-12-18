# C3: 多重检验校正（Romano-Wolf max-stat，null=标签循环平移）

- 面板：345,595 行 × 17 信号 × 4 horizon = **68 个检验**
- null：标签循环平移（offset ≥2h），B=500，α=0.05；同一 offset 作用全检验（保持家族相关）
- 家族临界值 = **10.26**（naive 临界值 1.96，膨胀 5.2×）

## 结果：naive |t|>1.96 计 **47** 个；RW 校正后存活 **42** 个

存活检验（按 |t| 降序）：
| 信号 | horizon | t |
|---|---|---|
| microprice_gated | 1000ms | +233.8 |
| microprice_offset | 1000ms | +224.5 |
| queue_race | 1000ms | +224.5 |
| top_imbalance | 1000ms | +224.5 |
| composite_alpha | 1000ms | +216.5 |
| microprice_gated | 500ms | +209.8 |
| microprice_offset | 500ms | +203.2 |
| queue_race | 500ms | +203.2 |
| top_imbalance | 500ms | +203.2 |
| microprice_gated | 5000ms | +202.2 |
| composite_alpha | 500ms | +196.5 |
| obi_l5 | 1000ms | +195.0 |
| microprice_offset | 5000ms | +188.9 |
| queue_race | 5000ms | +188.9 |
| top_imbalance | 5000ms | +188.9 |
| composite_alpha | 5000ms | +182.7 |
| microprice_gated | 100ms | +175.2 |
| obi_l5 | 500ms | +174.9 |
| microprice_offset | 100ms | +171.3 |
| queue_race | 100ms | +171.3 |
| top_imbalance | 100ms | +171.3 |
| obi_l5 | 5000ms | +166.6 |
| composite_alpha | 100ms | +166.2 |
| obi_l5 | 100ms | +147.2 |
| net_passive_z | 1000ms | +131.8 |
| hawkes_flow | 1000ms | +131.2 |
| net_passive_z | 500ms | +120.2 |
| hawkes_flow | 500ms | +116.5 |
| hawkes_flow | 5000ms | +115.5 |
| net_passive_z | 5000ms | +109.2 |
| net_passive_z | 100ms | +102.7 |
| hawkes_flow | 100ms | +96.7 |
| taker_s | 1000ms | +87.6 |
| taker_s | 5000ms | +78.6 |
| taker_s | 500ms | +77.2 |
| taker_s | 100ms | +63.9 |
| mlofi_l5 | 1000ms | +56.1 |
| mlofi_l5 | 500ms | +54.1 |
| mlofi_l5 | 100ms | +47.8 |
| mlofi_l5 | 5000ms | +44.1 |
| book_update_imbalance | 1000ms | -13.5 |
| book_update_imbalance | 5000ms | -12.8 |

未存活的 top-10：
| 信号 | horizon | t |
|---|---|---|
| book_update_imbalance | 500ms | -10.1 |
| book_update_imbalance | 100ms | -7.7 |
| trade_sign_acf | 5000ms | +5.6 |
| trade_sign_acf | 1000ms | +3.5 |
| vwap_spread | 5000ms | -2.2 |
| spread_z | 5000ms | -2.0 |
| trade_sign_acf | 500ms | +1.9 |
| vpin | 500ms | -1.7 |
| rv_jump_ratio | 500ms | -1.7 |
| spread_z | 1000ms | -1.5 |

- 方法学记录：前版「联合重采样」不构成 null（保留真实预测力→临界值≈t 本身→0 幸存的假结论），已废弃；本版标签平移才是正确施加零假设
