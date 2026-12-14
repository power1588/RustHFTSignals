# T3 Alpha 研究报告：CatBoost + SHAP 特征筛选

- 数据：24h 双币特征面板（BTC 345595 行 / ETH 345589 行，250ms 网格，无前视时间切分 70/30）
- 特征：25 个（15 信号 + 10 原始输入，None 补 0）
- 标签：未来中间价方向（|Δmid| > 0.5×spread，flat 剔除）

| horizon | BTC OOS | ETH OOS | BTC→ETH | ETH→BTC |
|---|---|---|---|---|
| 1000ms | 0.8640 | 0.8800 | 0.8568 | 0.9075 |
| 5000ms | 0.6596 | 0.6777 | 0.6915 | 0.7455 |

## SHAP 特征重要性（1000ms）

| 排名 | 特征 | BTC | ETH |
|---|---|---|---|
| 1 | top_imbalance | 0.4398 | 0.4769 |
| 2 | ask_qty | 0.3614 | 0.1981 |
| 3 | queue_race | 0.3594 | 0.2899 |
| 4 | microprice_offset | 0.2877 | 0.4420 |
| 5 | microprice_gated | 0.2331 | 0.3498 |
| 6 | bid_qty | 0.2293 | 0.2517 |
| 7 | rv_jump_ratio | 0.1725 | 0.0619 |
| 8 | composite_alpha | 0.1272 | 0.0413 |
| 9 | net_passive_z | 0.1188 | 0.0625 |
| 10 | obi_l5 | 0.1117 | 0.0460 |
| 11 | trade_intensity_z | 0.0947 | 0.0792 |
| 12 | depth_bid_updates_s | 0.0942 | 0.0940 |
| 13 | buy_vol_s | 0.0745 | 0.0572 |
| 14 | buys_last_step | 0.0660 | 0.0163 |
| 15 | trade_sign_acf | 0.0656 | 0.0491 |

跨资产 SHAP 排序 Spearman 相关：**0.777**

## SHAP 特征重要性（5000ms）

| 排名 | 特征 | BTC | ETH |
|---|---|---|---|
| 1 | microprice_offset | 0.2708 | 0.1260 |
| 2 | top_imbalance | 0.1525 | 0.2232 |
| 3 | rv_jump_ratio | 0.1427 | 0.0852 |
| 4 | queue_race | 0.1362 | 0.1180 |
| 5 | microprice_gated | 0.1259 | 0.1357 |
| 6 | bid_qty | 0.1236 | 0.1118 |
| 7 | ask_qty | 0.1016 | 0.0646 |
| 8 | trade_intensity_z | 0.0793 | 0.0482 |
| 9 | obi_l5 | 0.0698 | 0.0692 |
| 10 | depth_ask_updates_s | 0.0685 | 0.0595 |
| 11 | buy_vol_s | 0.0685 | 0.0393 |
| 12 | trade_sign_acf | 0.0684 | 0.0552 |
| 13 | depth_bid_updates_s | 0.0552 | 0.0422 |
| 14 | mlofi_l5 | 0.0503 | 0.0217 |
| 15 | net_passive_z | 0.0475 | 0.0581 |

跨资产 SHAP 排序 Spearman 相关：**0.872**

