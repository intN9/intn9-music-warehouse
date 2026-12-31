// T-005 故意失败用例探针：只用于验证 PR CI 能拦下失败测试，不合入 main。
// 期望：`build` 检查在 “Rust unit tests” 步骤变红。
#[test]
fn intentional_ci_failure_probe() {
    assert_eq!(1, 2, "T-005 intentional failing test probe");
}
