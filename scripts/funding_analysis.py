#!/usr/bin/env python3
"""C5 前置研究：永续合约资金费率与基差的本地历史分析。

数据（data.binance.vision 公开月度/日度包，data_perp/）：
- fundingRate（2026-06~11，8h 结算）
- markPriceKlines 1m + klines 1m（2026-11）→ 基差 = mark_close − last_close

分析：
  A1 费率结构：分布、月度漂移、正负占比、极值事件
  A2 基差动态：分布（bp）、AR(1) 均值回归半衰期
  A3 费率预测力（论文口径简化）：费率 z → 后续 8h/24h 收益 t 值；费率极值事件研究
  A4 基差预测力：基差 z → 后续 1h/4h 收益 t 值

用法：python3 scripts/funding_analysis.py <data_perp_dir> <out.md>
"""
import glob
import os
import sys

import numpy as np


def load_funding(d):
    rows = []
    for p in sorted(glob.glob(os.path.join(d, "BTCUSDC-fundingRate-*.csv"))):
        with open(p) as f:
            f.readline()  # header
            for line in f:
                ts, itv, rate = line.strip().split(",")
                rows.append((int(ts), int(itv), float(rate)))
    rows.sort()
    return np.array([r[0] for r in rows]), np.array([r[2] for r in rows]), rows


def load_klines(p):
    ts, close = [], []
    with open(p) as f:
        f.readline()
        for line in f:
            v = line.strip().split(",")
            ts.append(int(v[0]))
            close.append(float(v[4]))
    return np.array(ts, np.int64), np.array(close)


def tval(y, x):
    """简单 OLS t（x→y）。"""
    x = np.asarray(x, float)
    y = np.asarray(y, float)
    n = len(x)
    if n < 20:
        return float("nan")
    beta = np.cov(x, y)[0, 1] / np.var(x)
    resid = y - beta * x - y.mean() + beta * x.mean()
    se = np.sqrt(resid.var() / np.var(x) / n)
    return beta / se if se > 0 else float("nan")


def main():
    d, out_md = sys.argv[1], sys.argv[2]
    L = ["# C5 前置：USDC 永续资金费率与基差历史分析（本地公开数据）", ""]

    # A1 费率结构
    fts, frates, frows = load_funding(d)
    import datetime as _dt
    L.append(f"## A1 资金费率结构（2026-06~11，n={len(frates)}，8h 结算）")
    L.append("")
    q = np.percentile(frates, [5, 25, 50, 75, 95])
    L.append(f"- 分布：p5 {q[0]*100:.4f}% / p25 {q[1]*100:.4f}% / 中位 {q[2]*100:.4f}% / p75 {q[3]*100:.4f}% / p95 {q[4]*100:.4f}%；均值 {frates.mean()*100:.4f}%")
    L.append(f"- 正费率占比 {100*(frates > 0).mean():.1f}%；日化均值 {frates.mean()*3*100:.3f}%/日（8h×3）")
    L.append(f"- 费率上限 0.01%（8h）：触顶占比 {100*(frates >= 0.000999).mean():.1f}%")
    mon = {}
    for ts, itv, r in frows:
        m = _dt.datetime.utcfromtimestamp(ts / 1000).strftime("%Y-%m")
        mon.setdefault(m, []).append(r)
    L.append("- 月度均值：" + " / ".join(f"{m} {np.mean(v)*100:.4f}%" for m, v in sorted(mon.items())))
    L.append("")

    # A2 基差（mark−last）
    mts, mclose = load_klines(glob.glob(os.path.join(d, "mark", "*.csv"))[0])
    lts, lclose = load_klines(glob.glob(os.path.join(d, "last", "*.csv"))[0])
    assert (mts == lts).all()
    basis = (mclose - lclose) / lclose * 1e4  # bp
    L.append(f"## A2 基差动态（2026-11，1m，n={len(basis):,}）")
    L.append("")
    bq = np.percentile(basis, [5, 25, 50, 75, 95])
    L.append(f"- 基差 = mark − last（bp）：p5 {bq[0]:.3f} / p25 {bq[1]:.3f} / 中位 {bq[2]:.3f} / p75 {bq[3]:.3f} / p95 {bq[4]:.3f}；均值 {basis.mean():.3f}bp；|基差|>1bp 占比 {100*(np.abs(basis)>1).mean():.1f}%")
    # AR(1) 均值回归半衰期（1m 步）
    b0 = basis[:-1] - basis.mean()
    b1 = basis[1:] - basis.mean()
    rho = np.cov(b0, b1)[0, 1] / np.var(b0)
    hl = -np.log(0.5) / -np.log(abs(rho)) if 0 < abs(rho) < 1 else float("inf")
    L.append(f"- AR(1) ρ={rho:.4f} → 均值回归半衰期 ≈ {hl:.1f} 分钟（基差是快变量，分钟级回归）")
    L.append("")

    # A3/A4 预测力（论文衍生品列的本地复验，z 分数口径）
    ret_8h = np.full(len(lclose), np.nan)
    idx8 = np.searchsorted(lts, lts + 8 * 3600_000, side="left")
    ok = idx8 < len(lclose)
    ret_8h[ok] = (lclose[idx8[ok]] - lclose[ok]) / lclose[ok]
    ret_1h = np.full(len(lclose), np.nan)
    idx1 = np.searchsorted(lts, lts + 3600_000, side="left")
    ok1 = idx1 < len(lclose)
    ret_1h[ok1] = (lclose[idx1[ok1]] - lclose[ok1]) / lclose[ok1]
    ret_4h = np.full(len(lclose), np.nan)
    idx4 = np.searchsorted(lts, lts + 4 * 3600_000, side="left")
    ok4 = idx4 < len(lclose)
    ret_4h[ok4] = (lclose[idx4[ok4]] - lclose[ok4]) / lclose[ok4]

    # 费率 z → 8h/24h 收益（在费率时刻对齐；过滤越界与 NaN）
    f_idx = np.searchsorted(lts, fts, side="left")
    keep = (f_idx < len(lclose) - 2) & np.isfinite(ret_8h[np.clip(f_idx + 1, 0, len(lclose) - 1)])
    f_idx = f_idx[keep]
    fr = frates[keep]
    frz = (fr - fr.mean()) / (fr.std() + 1e-12)
    t_f8 = tval(ret_8h[np.clip(f_idx + 1, 0, len(lclose) - 1)], frz)
    idx24 = np.searchsorted(lts, lts[f_idx] + 24 * 3600_000, side="left")
    ok24 = idx24 < len(lclose)
    r24 = (lclose[idx24[ok24]] - lclose[f_idx[ok24]]) / lclose[f_idx[ok24]]
    t_f24 = tval(r24, frz[ok24])
    # 事件研究：费率 ≥p90 / <p10 后 8h 收益（≥ 含并列值——费率触顶时 p90=帽值）
    r8_f = ret_8h[np.clip(f_idx + 1, 0, len(ret_8h) - 1)]
    hi = fr >= np.quantile(fr, 0.9)
    lo = fr < np.quantile(fr, 0.1)
    r8_f = ret_8h[np.clip(f_idx + 1, 0, len(ret_8h) - 1)]
    L.append("## A3 费率预测力（论文口径简化：z 分数，单合约）")
    L.append("")
    L.append(f"- 费率 z → 后续 8h 收益：t = {t_f8:+.2f}；→ 后续 24h 收益：t = {t_f24:+.2f}（n={len(f_idx)}）")
    L.append(f"- 事件研究：高费率（≥p90，n={int(hi.sum())}）后 8h 均值收益 {r8_f[hi].mean()*1e4:+.1f}bp vs 低费率（<p10，n={int(lo.sum())}）后 {r8_f[lo].mean()*1e4:+.1f}bp")
    L.append("")

    # 基差 z → 1h/4h 收益（1m 全样本，2σ 截尾防极端）
    bz = (basis - basis.mean()) / (basis.std() + 1e-12)
    m = np.isfinite(ret_1h) & (np.abs(bz) < 2)
    t_b1 = tval(ret_1h[m], bz[m])
    m4 = np.isfinite(ret_4h) & (np.abs(bz) < 2)
    t_b4 = tval(ret_4h[m4], bz[m4])
    L.append("## A4 基差预测力（1m 全样本）")
    L.append("")
    L.append(f"- 基差 z → 后续 1h 收益：t = {t_b1:+.2f}；→ 后续 4h 收益：t = {t_b4:+.2f}")
    sign = "正基差→后续涨（动量）" if t_b1 > 0 else "正基差→后续跌（回归）"
    L.append(f"- 符号解读：{sign}")
    L.append("")

    L.append("## 口径警示")
    L.append("- 单合约（BTCUSDC）6 个月费率 + 1 个月基差；论文是 100 合约横截面 + 60 日 z——此为方向性预检，非论文级结论")
    L.append("- t 值未做自相关稳健化（重叠收益）；多重检验未校正（A3/A4 共 4 检验）")
    L.append("- OI 与强平历史不可得（AWS 录制补）")
    with open(out_md, "w") as f:
        f.write("\n".join(L) + "\n")
    print("\n".join(L[:14]))
    print("report written:", out_md)


if __name__ == "__main__":
    main()
