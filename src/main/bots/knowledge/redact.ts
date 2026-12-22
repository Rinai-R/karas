import { redactString } from '../../../shared/observability/redactor'

const restricted =
  /(?:^|[^a-z])(?:env(?:ironments?|vars?)?|private|personal|confidential|credentials?|secrets?|passwords?|api[ _-]?keys?|access[ _-]?tokens?|raw[ _-]?(?:data|logs?))(?:$|[^a-z])|环境|私密|私人|私有|隐私|个人信息|个人资料|凭据|凭证|机密|保密|密钥|密码|令牌|原始数据|原始日志/i

export function restrictedLabel(label: string): boolean {
  const normalized = label.normalize('NFKC').replace(/\p{Cf}/gu, '')
  return restricted.test(normalized.replace(/([a-z])([A-Z])/g, '$1 $2'))
}

const sensitiveLabel =
  /(?:password|passwd|secret|(?:api|private|access|client)[ _-]?key|auth(?:orization)?|token|cookie|session[ _-]?id|bearer|email|phone|username|密码|口令|秘钥|密钥|令牌|邮箱|电话|手机|住址|姓名|身份证|客户(?:名|数据)|用户(?:名|数据))["'`*_]*(?:[:=：]|\s+\S)/i
const sensitiveValue =
  /@|\b(?:sk-|gh[pousr]_|xox[baprs]-|AKIA)[\w-]{6,}|\b(?:\d{1,3}\.){3}\d{1,3}\b|(?:\d[ ()-]?){10,}|-----BEGIN |\p{Cc}(?<![\r\n\t])/u
const path = /[\\/][^\s/]|:\/\/|(?:^|\s)\.(?:env|ssh|config)\b|\.(?:md|pem|key|p12)\b|%(?:2f|5c)/i

// Drop the whole field so trailing path components and multi-word values cannot survive.
export function redactKnowledge(text: string): string {
  const normalized = text.normalize('NFKC').replace(/\p{Cf}/gu, '')
  if (
    sensitiveLabel.test(normalized) ||
    sensitiveValue.test(normalized) ||
    path.test(normalized) ||
    redactString(normalized, 'server') !== normalized
  ) {
    return '[redacted]'
  }
  return text
}
