#!/bin/bash
# RustHFTSignals 一键安装脚本
# 适用于 Ubuntu/Debian/CentOS/RHEL 系统

set -e

# 颜色定义
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

# 日志函数
log_info() {
    echo -e "${BLUE}[INFO]${NC} $1"
}

log_success() {
    echo -e "${GREEN}[SUCCESS]${NC} $1"
}

log_warning() {
    echo -e "${YELLOW}[WARNING]${NC} $1"
}

log_error() {
    echo -e "${RED}[ERROR]${NC} $1"
}

# 检查是否为 root 用户
check_root() {
    if [[ $EUID -eq 0 ]]; then
        log_error "请不要使用 root 用户运行此脚本"
        exit 1
    fi
}

# 检测操作系统
detect_os() {
    if [[ -f /etc/os-release ]]; then
        . /etc/os-release
        OS=$NAME
        VER=$VERSION_ID
    elif type lsb_release >/dev/null 2>&1; then
        OS=$(lsb_release -si)
        VER=$(lsb_release -sr)
    elif [[ -f /etc/redhat-release ]]; then
        OS="CentOS"
        VER=$(rpm -q --qf "%{VERSION}" $(rpm -q --whatprovides redhat-release))
    else
        log_error "无法检测操作系统"
        exit 1
    fi
    
    log_info "检测到操作系统: $OS $VER"
}

# 检查系统要求
check_requirements() {
    log_info "检查系统要求..."
    
    # 检查内存
    MEM_GB=$(free -g | awk '/^Mem:/{print $2}')
    if [ "$MEM_GB" -lt 4 ]; then
        log_warning "内存不足 4GB (当前: ${MEM_GB}GB)，可能影响性能"
    else
        log_success "内存检查通过: ${MEM_GB}GB"
    fi
    
    # 检查磁盘空间
    DISK_GB=$(df -BG . | awk 'NR==2 {print int($4)}')
    if [ "$DISK_GB" -lt 20 ]; then
        log_error "磁盘空间不足 20GB (当前可用: ${DISK_GB}GB)"
        exit 1
    else
        log_success "磁盘空间检查通过: ${DISK_GB}GB 可用"
    fi
    
    # 检查网络连接
    if ping -c 1 google.com &> /dev/null; then
        log_success "网络连接正常"
    else
        log_error "网络连接失败，请检查网络设置"
        exit 1
    fi
}

# 安装基础工具
install_basic_tools() {
    log_info "安装基础工具..."
    
    if [[ "$OS" == *"Ubuntu"* ]] || [[ "$OS" == *"Debian"* ]]; then
        sudo apt update
        sudo apt install -y curl wget git vim unzip
    elif [[ "$OS" == *"CentOS"* ]] || [[ "$OS" == *"Red Hat"* ]]; then
        sudo yum update -y
        sudo yum install -y curl wget git vim unzip
    else
        log_error "不支持的操作系统: $OS"
        exit 1
    fi
    
    log_success "基础工具安装完成"
}

# 安装 Docker
install_docker() {
    log_info "检查 Docker 安装状态..."
    
    if command -v docker &> /dev/null; then
        DOCKER_VERSION=$(docker --version | cut -d' ' -f3 | cut -d',' -f1)
        log_success "Docker 已安装: $DOCKER_VERSION"
        
        # 检查 Docker 服务状态
        if ! sudo systemctl is-active --quiet docker; then
            log_info "启动 Docker 服务..."
            sudo systemctl start docker
            sudo systemctl enable docker
        fi
        
        return
    fi
    
    log_info "安装 Docker..."
    
    # 使用官方安装脚本
    curl -fsSL https://get.docker.com -o get-docker.sh
    sudo sh get-docker.sh
    rm get-docker.sh
    
    # 启动 Docker 服务
    sudo systemctl start docker
    sudo systemctl enable docker
    
    # 添加用户到 docker 组
    sudo usermod -aG docker $USER
    
    log_success "Docker 安装完成"
    log_warning "请重新登录或运行 'newgrp docker' 以应用用户组更改"
}

# 安装 Docker Compose
install_docker_compose() {
    log_info "检查 Docker Compose 安装状态..."
    
    if command -v docker-compose &> /dev/null; then
        COMPOSE_VERSION=$(docker-compose --version | cut -d' ' -f3 | cut -d',' -f1)
        log_success "Docker Compose 已安装: $COMPOSE_VERSION"
        return
    fi
    
    log_info "安装 Docker Compose..."
    
    # 获取最新版本
    COMPOSE_VERSION=$(curl -s https://api.github.com/repos/docker/compose/releases/latest | grep 'tag_name' | cut -d\" -f4)
    
    # 下载并安装
    sudo curl -L "https://github.com/docker/compose/releases/download/${COMPOSE_VERSION}/docker-compose-$(uname -s)-$(uname -m)" -o /usr/local/bin/docker-compose
    sudo chmod +x /usr/local/bin/docker-compose
    
    # 创建软链接
    sudo ln -sf /usr/local/bin/docker-compose /usr/bin/docker-compose
    
    log_success "Docker Compose 安装完成: $COMPOSE_VERSION"
}

# 克隆项目
clone_project() {
    log_info "获取项目代码..."
    
    PROJECT_DIR="RustHFTSignals"
    
    if [ -d "$PROJECT_DIR" ]; then
        log_info "项目目录已存在，更新代码..."
        cd $PROJECT_DIR
        git pull origin develop
    else
        log_info "克隆项目代码..."
        # 注意：这里需要替换为实际的仓库地址
        if [ -n "$REPO_URL" ]; then
            git clone $REPO_URL $PROJECT_DIR
        else
            log_error "请设置 REPO_URL 环境变量或手动克隆项目"
            log_info "示例: export REPO_URL=https://github.com/your-username/RustHFTSignals.git"
            exit 1
        fi
        cd $PROJECT_DIR
        git checkout develop
    fi
    
    log_success "项目代码准备完成"
}

# 配置环境
setup_environment() {
    log_info "配置环境..."
    
    # 复制环境配置文件
    if [ ! -f ".env" ]; then
        cp .env.example .env
        log_success "已创建 .env 配置文件"
        
        # 生成随机密码
        RANDOM_PASSWORD=$(openssl rand -base64 32 | tr -d "=+/" | cut -c1-25)
        RANDOM_TOKEN=$(openssl rand -base64 64 | tr -d "=+/" | cut -c1-50)
        
        # 更新配置文件
        sed -i "s/hft_redis_password/$RANDOM_PASSWORD/g" .env
        sed -i "s/hft_admin_password/$RANDOM_PASSWORD/g" .env
        sed -i "s/hft-super-secret-auth-token/$RANDOM_TOKEN/g" .env
        
        log_info "已生成随机密码和令牌"
        log_warning "请根据需要修改 .env 文件中的其他配置"
    else
        log_success ".env 配置文件已存在"
    fi
    
    # 设置脚本权限
    chmod +x scripts/*.sh
    log_success "脚本权限设置完成"
    
    # 创建必要的目录
    mkdir -p logs backups config
    log_success "目录结构创建完成"
}

# 检查 Docker 权限
check_docker_permission() {
    log_info "检查 Docker 权限..."
    
    if ! docker info > /dev/null 2>&1; then
        log_error "Docker 权限不足或服务未运行"
        log_info "请运行以下命令之一："
        log_info "1. newgrp docker  # 应用用户组更改"
        log_info "2. sudo systemctl start docker  # 启动 Docker 服务"
        log_info "3. 重新登录系统"
        exit 1
    fi
    
    log_success "Docker 权限检查通过"
}

# 启动服务
start_services() {
    log_info "启动服务..."
    
    # 检查端口占用
    if lsof -Pi :8086 -sTCP:LISTEN -t >/dev/null 2>&1; then
        log_error "端口 8086 已被占用，请停止占用该端口的服务"
        lsof -i :8086
        exit 1
    fi
    
    if lsof -Pi :6379 -sTCP:LISTEN -t >/dev/null 2>&1; then
        log_error "端口 6379 已被占用，请停止占用该端口的服务"
        lsof -i :6379
        exit 1
    fi
    
    # 启动服务
    log_info "构建 Docker 镜像..."
    docker-compose build
    
    log_info "启动基础服务 (InfluxDB, Redis)..."
    docker-compose up -d influxdb redis
    
    # 等待服务就绪
    log_info "等待服务启动..."
    sleep 30
    
    # 检查服务健康状态
    for i in {1..10}; do
        if docker-compose ps | grep -q "healthy"; then
            break
        fi
        log_info "等待服务健康检查... ($i/10)"
        sleep 10
    done
    
    log_info "启动 HFT 应用..."
    docker-compose up -d hft_signals
    
    log_success "服务启动完成"
}

# 验证安装
verify_installation() {
    log_info "验证安装..."
    
    # 等待应用启动
    sleep 30
    
    # 检查容器状态
    if docker-compose ps | grep -q "Up"; then
        log_success "容器服务正常运行"
    else
        log_error "容器服务启动失败"
        docker-compose ps
        return 1
    fi
    
    # 检查 InfluxDB 连接
    if curl -f http://localhost:8086/ping > /dev/null 2>&1; then
        log_success "InfluxDB 连接正常"
    else
        log_warning "InfluxDB 连接失败，请检查服务状态"
    fi
    
    # 检查 Redis 连接
    if docker-compose exec -T redis redis-cli -a $(grep REDIS_URL .env | cut -d'@' -f1 | cut -d':' -f3) ping > /dev/null 2>&1; then
        log_success "Redis 连接正常"
    else
        log_warning "Redis 连接失败，请检查服务状态"
    fi
    
    # 检查应用日志
    if docker-compose logs hft_signals | grep -q "WebSocket连接成功"; then
        log_success "应用连接正常"
    else
        log_warning "应用可能还在启动中，请稍后检查日志"
    fi
    
    log_success "安装验证完成"
}

# 显示安装结果
show_result() {
    echo ""
    echo "🎉 RustHFTSignals 安装完成！"
    echo ""
    echo "📊 访问地址:"
    echo "   InfluxDB UI: http://localhost:8086"
    echo "   用户名: admin"
    echo "   密码: $(grep INFLUXDB_INIT_PASSWORD docker-compose.yml | cut -d'=' -f2)"
    echo ""
    echo "📝 常用命令:"
    echo "   查看服务状态: docker-compose ps"
    echo "   查看日志: ./scripts/logs.sh"
    echo "   停止服务: ./scripts/stop.sh"
    echo "   重启服务: docker-compose restart"
    echo ""
    echo "📁 重要文件:"
    echo "   环境配置: .env"
    echo "   服务编排: docker-compose.yml"
    echo "   部署文档: DEPLOYMENT_GUIDE.md"
    echo ""
    echo "🔧 故障排查:"
    echo "   查看应用日志: docker-compose logs -f hft_signals"
    echo "   查看所有日志: docker-compose logs -f"
    echo "   重新构建: docker-compose up -d --build"
    echo ""
    echo "📖 更多信息请查看 README_DOCKER.md"
}

# 清理函数
cleanup() {
    log_info "清理临时文件..."
    rm -f get-docker.sh
}

# 主安装流程
main() {
    echo "🚀 RustHFTSignals 一键安装脚本"
    echo "================================"
    echo ""
    
    # 设置清理陷阱
    trap cleanup EXIT
    
    # 执行安装步骤
    check_root
    detect_os
    check_requirements
    install_basic_tools
    install_docker
    install_docker_compose
    
    # 如果是新安装 Docker，提示用户重新登录
    if ! groups | grep -q docker; then
        log_warning "检测到 Docker 用户组更改，请重新登录后继续安装"
        log_info "或者运行: newgrp docker && $0"
        exit 0
    fi
    
    clone_project
    setup_environment
    check_docker_permission
    start_services
    verify_installation
    show_result
    
    log_success "安装完成！"
}

# 检查参数
if [[ "$1" == "--help" ]] || [[ "$1" == "-h" ]]; then
    echo "RustHFTSignals 一键安装脚本"
    echo ""
    echo "用法: $0 [选项]"
    echo ""
    echo "环境变量:"
    echo "  REPO_URL    项目仓库地址"
    echo ""
    echo "选项:"
    echo "  -h, --help  显示帮助信息"
    echo ""
    echo "示例:"
    echo "  export REPO_URL=https://github.com/your-username/RustHFTSignals.git"
    echo "  $0"
    exit 0
fi

# 执行主函数
main "$@"