# T3-3 因子正交性研究（Spearman 相关矩阵，1h BTC 10,812 行）

## 冗余簇确认（设计已知）
- microprice_offset ≡ queue_race ≡ top_imbalance：ρ=1.000（一阶微观价与顶档失衡的解析同构，先前已证）
- microprice_gated 0.983、composite_alpha 0.92（其 30% 权重来自 top）、obi_l5 0.87 同簇

## 新因子 hawkes_flow 的正交性
| 对手 | ρ |
|---|---|
| taker_s | +0.755 |
| composite_alpha | +0.727 |
| microprice_gated | +0.573 |
| obi_l5 | +0.570 |
| top_imbalance | +0.561 |

- 与 taker_s 重叠显著但非冗余：hawkes 的增量 = 指数衰减记忆结构（2s 核）对到达簇发的时序加权
- 与簿类（microprice/obi）相关 0.56~0.57，正交性中等偏好

## hawkes_flow 统计（1h）
- 覆盖 99.5%，均值 +0.032（轻微买倾），std 0.619

## 投研含义
- 冗余簇（microprice 族 + composite）可在 ML 特征面板中降维/去重（SHAP 前五中占三席的簿族实为同一信息源的不同包装）
- hawkes_flow 定位：taker 流类的时序增强变体，适合作为 ML 面板特征而非独立信号
