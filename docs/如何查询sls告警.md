1. GetLogs — 查询告警历史日志（核心接口）
产品：Sls（日志服务）
版本：2020-12-30
API 文档：GetLogs - 查询日志库日志
用途：查询 internal-alert-history 或 internal-alert-center-log Logstore 中的告警执行历史日志。
主要请求参数：
参数名	位置	类型	必填	说明
project	host	string	是	Project 名称（旧版为告警所属 Project，新版为 sls-alert-主账号ID-区域）
logstore	path	string	是	Logstore 名称（旧版填 internal-alert-history，新版填 internal-alert-center-log）
Accept-Encoding	header	string	否	压缩方式，如 lz4
body	body	object	是	请求结构体，包含查询语句、时间范围等
使用方式：通过 GetLogs 接口，指定对应的 Project 和 Logstore，使用查询语句过滤告警记录。例如：
查询所有已触发的告警：Fired: true
查询特定告警规则的执行记录：AlertName: alert-xxxx
查询执行失败的记录：Status: Failed