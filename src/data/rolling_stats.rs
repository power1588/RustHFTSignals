use crate::infrastructure::error::{HftError, HftResult};
use std::collections::VecDeque;

/// 滚动统计器 - 用于计算滑动窗口内的统计指标
pub struct RollingStats {
    /// 数据窗口
    window: VecDeque<f64>,
    /// 窗口大小
    window_size: usize,
    /// 当前数据总和（用于快速计算均值）
    sum: f64,
    /// 当前数据平方和（用于快速计算方差）
    sum_squares: f64,
}

impl RollingStats {
    /// 创建新的滚动统计器
    pub fn new(window_size: usize) -> Self {
        Self {
            window: VecDeque::with_capacity(window_size),
            window_size,
            sum: 0.0,
            sum_squares: 0.0,
        }
    }

    /// 添加新数据点
    pub fn add(&mut self, value: f64) {
        // 如果窗口已满，移除最旧的数据
        if self.window.len() >= self.window_size {
            if let Some(old_value) = self.window.pop_front() {
                self.sum -= old_value;
                self.sum_squares -= old_value * old_value;
            }
        }

        // 添加新数据
        self.window.push_back(value);
        self.sum += value;
        self.sum_squares += value * value;
    }

    /// 计算均值
    pub fn mean(&self) -> f64 {
        if self.window.is_empty() {
            0.0
        } else {
            self.sum / self.window.len() as f64
        }
    }

    /// 计算方差
    pub fn variance(&self) -> f64 {
        let n = self.window.len() as f64;
        if n <= 1.0 {
            return 0.0;
        }

        let mean = self.mean();
        (self.sum_squares / n) - (mean * mean)
    }

    /// 计算标准差
    pub fn std(&self) -> f64 {
        self.variance().sqrt()
    }

    /// 计算Z-score
    pub fn z_score(&self, value: f64) -> f64 {
        let std_dev = self.std();
        if std_dev == 0.0 {
            0.0
        } else {
            (value - self.mean()) / std_dev
        }
    }

    /// 获取当前窗口大小
    pub fn len(&self) -> usize {
        self.window.len()
    }

    /// 检查窗口是否为空
    pub fn is_empty(&self) -> bool {
        self.window.is_empty()
    }

    /// 检查窗口是否已满
    pub fn is_full(&self) -> bool {
        self.window.len() >= self.window_size
    }

    /// 获取最新值
    pub fn latest(&self) -> Option<f64> {
        self.window.back().copied()
    }

    /// 获取最旧值
    pub fn oldest(&self) -> Option<f64> {
        self.window.front().copied()
    }

    /// 获取窗口中的最小值
    pub fn min(&self) -> Option<f64> {
        self.window.iter().min_by(|a, b| a.partial_cmp(b).unwrap())
            .copied()
    }

    /// 获取窗口中的最大值
    pub fn max(&self) -> Option<f64> {
        self.window.iter().max_by(|a, b| a.partial_cmp(b).unwrap())
            .copied()
    }

    /// 计算百分位数
    pub fn percentile(&self, p: f64) -> Option<f64> {
        if self.window.is_empty() || p < 0.0 || p > 1.0 {
            return None;
        }

        let mut sorted: Vec<f64> = self.window.iter().copied().collect();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());

        let index = (p * (sorted.len() - 1) as f64).round() as usize;
        sorted.get(index).copied()
    }

    /// 重置统计器
    pub fn reset(&mut self) {
        self.window.clear();
        self.sum = 0.0;
        self.sum_squares = 0.0;
    }

    /// 获取窗口数据的副本
    pub fn data(&self) -> Vec<f64> {
        self.window.iter().copied().collect()
    }
}

/// 多维滚动统计器 - 用于同时跟踪多个指标
pub struct MultiRollingStats {
    stats: Vec<RollingStats>,
    labels: Vec<String>,
}

impl MultiRollingStats {
    /// 创建新的多维滚动统计器
    pub fn new(window_size: usize, labels: Vec<String>) -> Self {
        let stats = labels.iter()
            .map(|_| RollingStats::new(window_size))
            .collect();

        Self { stats, labels }
    }

    /// 添加多维数据点
    pub fn add(&mut self, values: &[f64]) -> HftResult<()> {
        if values.len() != self.stats.len() {
            return Err(HftError::InvalidInput(
                format!("Expected {} values, got {}", self.stats.len(), values.len())
            ));
        }

        for (stat, &value) in self.stats.iter_mut().zip(values.iter()) {
            stat.add(value);
        }

        Ok(())
    }

    /// 获取指定维度的统计器
    pub fn get_stats(&self, index: usize) -> Option<&RollingStats> {
        self.stats.get(index)
    }

    /// 根据标签获取统计器
    pub fn get_stats_by_label(&self, label: &str) -> Option<&RollingStats> {
        self.labels.iter()
            .position(|l| l == label)
            .and_then(|index| self.stats.get(index))
    }

    /// 获取所有维度的均值
    pub fn means(&self) -> Vec<f64> {
        self.stats.iter().map(|s| s.mean()).collect()
    }

    /// 获取所有维度的标准差
    pub fn stds(&self) -> Vec<f64> {
        self.stats.iter().map(|s| s.std()).collect()
    }

    /// 计算多维Z-score
    pub fn z_scores(&self, values: &[f64]) -> HftResult<Vec<f64>> {
        if values.len() != self.stats.len() {
            return Err(HftError::InvalidInput(
                format!("Expected {} values, got {}", self.stats.len(), values.len())
            ));
        }

        let z_scores = self.stats.iter()
            .zip(values.iter())
            .map(|(stat, &value)| stat.z_score(value))
            .collect();

        Ok(z_scores)
    }

    /// 重置所有统计器
    pub fn reset(&mut self) {
        for stat in &mut self.stats {
            stat.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rolling_mean_calculation() {
        let mut stats = RollingStats::new(3); // 3个数据点的窗口
        
        stats.add(10.0);
        assert_eq!(stats.mean(), 10.0);
        
        stats.add(20.0);
        assert_eq!(stats.mean(), 15.0);
        
        stats.add(30.0);
        assert_eq!(stats.mean(), 20.0);
        
        stats.add(40.0); // 滚动窗口，移除第一个
        assert_eq!(stats.mean(), 30.0); // (20+30+40)/3
    }

    #[test]
    fn test_rolling_std_calculation() {
        let mut stats = RollingStats::new(3);
        stats.add(10.0);
        stats.add(20.0);
        stats.add(30.0);
        
        let expected_variance = ((10.0f64 - 20.0).powi(2) + (20.0f64 - 20.0).powi(2) + (30.0f64 - 20.0).powi(2)) / 3.0;
        let expected_std = expected_variance.sqrt();
        
        assert!((stats.std() - expected_std).abs() < 0.001);
    }

    #[test]
    fn test_z_score_calculation() {
        let mut stats = RollingStats::new(5);
        for value in [10.0, 12.0, 14.0, 16.0, 18.0] {
            stats.add(value);
        }
        
        let z_score = stats.z_score(20.0);
        assert!(z_score > 0.0); // 20.0 高于均值
        
        let z_score = stats.z_score(8.0);
        assert!(z_score < 0.0); // 8.0 低于均值
    }

    #[test]
    fn test_empty_window() {
        let stats = RollingStats::new(5);
        
        assert_eq!(stats.mean(), 0.0);
        assert_eq!(stats.std(), 0.0);
        assert_eq!(stats.z_score(10.0), 0.0);
        assert!(stats.is_empty());
        assert!(!stats.is_full());
    }

    #[test]
    fn test_single_value_window() {
        let mut stats = RollingStats::new(5);
        stats.add(10.0);
        
        assert_eq!(stats.mean(), 10.0);
        assert_eq!(stats.std(), 0.0);
        assert_eq!(stats.z_score(10.0), 0.0);
    }

    #[test]
    fn test_window_overflow() {
        let mut stats = RollingStats::new(3);
        
        // 添加超过窗口大小的数据
        for i in 1..=5 {
            stats.add(i as f64);
        }
        
        assert_eq!(stats.len(), 3);
        assert!(stats.is_full());
        assert_eq!(stats.data(), vec![3.0, 4.0, 5.0]); // 只保留最后3个
    }

    #[test]
    fn test_min_max_values() {
        let mut stats = RollingStats::new(5);
        
        for value in [10.0, 5.0, 15.0, 3.0, 12.0] {
            stats.add(value);
        }
        
        assert_eq!(stats.min(), Some(3.0));
        assert_eq!(stats.max(), Some(15.0));
    }

    #[test]
    fn test_percentile_calculation() {
        let mut stats = RollingStats::new(5);
        
        for value in [1.0, 2.0, 3.0, 4.0, 5.0] {
            stats.add(value);
        }
        
        assert_eq!(stats.percentile(0.0), Some(1.0));  // 最小值
        assert_eq!(stats.percentile(0.5), Some(3.0));  // 中位数
        assert_eq!(stats.percentile(1.0), Some(5.0));  // 最大值
    }

    #[test]
    fn test_latest_oldest_values() {
        let mut stats = RollingStats::new(3);
        
        stats.add(10.0);
        stats.add(20.0);
        stats.add(30.0);
        
        assert_eq!(stats.latest(), Some(30.0));
        assert_eq!(stats.oldest(), Some(10.0));
        
        stats.add(40.0); // 滚动窗口
        assert_eq!(stats.latest(), Some(40.0));
        assert_eq!(stats.oldest(), Some(20.0)); // 10.0 被移除
    }

    #[test]
    fn test_reset_functionality() {
        let mut stats = RollingStats::new(3);
        
        stats.add(10.0);
        stats.add(20.0);
        stats.add(30.0);
        
        assert!(!stats.is_empty());
        
        stats.reset();
        
        assert!(stats.is_empty());
        assert_eq!(stats.mean(), 0.0);
        assert_eq!(stats.std(), 0.0);
    }

    #[test]
    fn test_multi_rolling_stats() {
        let labels = vec!["price".to_string(), "volume".to_string()];
        let mut multi_stats = MultiRollingStats::new(3, labels);
        
        // 添加数据点
        multi_stats.add(&[100.0, 1000.0]).unwrap();
        multi_stats.add(&[101.0, 1100.0]).unwrap();
        multi_stats.add(&[102.0, 1200.0]).unwrap();
        
        let means = multi_stats.means();
        assert_eq!(means, vec![101.0, 1100.0]);
        
        // 测试Z-score计算
        let z_scores = multi_stats.z_scores(&[105.0, 1500.0]).unwrap();
        assert!(z_scores[0] > 0.0); // 价格高于均值
        assert!(z_scores[1] > 0.0); // 交易量高于均值
    }

    #[test]
    fn test_multi_stats_by_label() {
        let labels = vec!["price".to_string(), "volume".to_string()];
        let mut multi_stats = MultiRollingStats::new(3, labels);
        
        multi_stats.add(&[100.0, 1000.0]).unwrap();
        
        let price_stats = multi_stats.get_stats_by_label("price").unwrap();
        assert_eq!(price_stats.mean(), 100.0);
        
        let volume_stats = multi_stats.get_stats_by_label("volume").unwrap();
        assert_eq!(volume_stats.mean(), 1000.0);
    }

    #[test]
    fn test_multi_stats_error_handling() {
        let labels = vec!["price".to_string(), "volume".to_string()];
        let mut multi_stats = MultiRollingStats::new(3, labels);
        
        // 错误的数据维度
        let result = multi_stats.add(&[100.0]); // 只有1个值，期望2个
        assert!(result.is_err());
        
        // 错误的Z-score计算维度
        let result = multi_stats.z_scores(&[100.0]); // 只有1个值，期望2个
        assert!(result.is_err());
    }
}