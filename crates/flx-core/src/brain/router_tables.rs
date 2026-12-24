//! Static zero-regex provider/model/endpoint classification tables for `BrainModelRouter`.
//! Packed as `'static` newline-delimited tables to avoid `__DATA_CONST` pointer relocations.

use crate::host::is_loopback_hostname;

use super::router::BrainProviderRegion;

const CN_HOST_SUFFIXES: &str = "\
deepseek.com=deepseek
dashscope.aliyuncs.com=qwen
aliyuncs.com=qwen
volces.com=doubao
volcengine.com=doubao
bigmodel.cn=glm
zhipuai.cn=glm
moonshot.cn=kimi
minimax.chat=minimax
minimaxi.com=minimax
baidubce.com=ernie
hunyuan.cloud.tencent.com=hunyuan
stepfun.com=stepfun
xf-yun.com=spark
baichuan-ai.com=baichuan
lingyiwanwu.com=yi
siliconflow.cn=siliconflow";

const OVERSEAS_HOST_SUFFIXES: &str = "\
openai.com=openai
chatgpt.com=openai
anthropic.com=anthropic
claude.ai=anthropic
generativelanguage.googleapis.com=google
aiplatform.googleapis.com=google
googleapis.com=google
x.ai=xai
groq.com=groq
openrouter.ai=openrouter
mistral.ai=mistral
cohere.com=cohere
perplexity.ai=perplexity
together.xyz=together
fireworks.ai=fireworks
amazonaws.com=bedrock";

const CN_MODEL_PREFIXES: &str = "\
deepseek=deepseek
qwen=qwen
qwq=qwen
tongyi=qwen
doubao=doubao
skylark=doubao
glm=glm
chatglm=glm
zhipu=glm
kimi=kimi
moonshot=kimi
minimax=minimax
abab=minimax
ernie=ernie
hunyuan=hunyuan
step-=stepfun
spark=spark
baichuan=baichuan
yi-=yi";

const OVERSEAS_MODEL_PREFIXES: &str = "\
openai=openai
gpt-=openai
gpt4=openai
o1=openai
o3=openai
o4=openai
chatgpt=openai
anthropic=anthropic
claude=anthropic
google=google
gemini=google
xai=xai
grok=xai
groq=groq
openrouter=openrouter
mistral=mistral
codestral=mistral
cohere=cohere
command-r=cohere
perplexity=perplexity
sonar=perplexity
llama-3-groq=groq";

const LOCAL_MODEL_PREFIXES: &str = "\
ollama/=local
ollama:=local
lmstudio/=local
mlx/=local
mlx-=local
local/=local
local:=local
llama.cpp/=local";

pub(crate) fn host_matches_suffix(host: &str, suffix: &str) -> bool {
    host == suffix
        || (host.len() > suffix.len()
            && host.ends_with(suffix)
            && host.as_bytes()[host.len() - suffix.len() - 1] == b'.')
}

#[inline(never)]
fn find_kv(table: &'static str, needle: &str, tail: Option<&str>) -> Option<&'static str> {
    let bytes = table.as_bytes();
    let mut start = 0usize;
    while start < bytes.len() {
        let mut end = start;
        let mut eq = None;
        while end < bytes.len() && bytes[end] != b'\n' {
            if bytes[end] == b'=' && eq.is_none() {
                eq = Some(end);
            }
            end += 1;
        }
        if let Some(eq_idx) = eq {
            let key = &table[start..eq_idx];
            let matched = match tail {
                None => host_matches_suffix(needle, key),
                Some(t) => needle.starts_with(key) || t.starts_with(key),
            };
            if matched {
                return Some(&table[eq_idx + 1..end]);
            }
        }
        start = end + 1;
    }
    None
}

#[inline(never)]
pub(crate) fn classify_provider(
    model: Option<&str>,
    host: Option<&str>,
) -> (BrainProviderRegion, &'static str) {
    if let Some(h) = host {
        if is_loopback_hostname(h) || h == "127.0.0.1" || h == "::1" {
            return (BrainProviderRegion::Local, "local");
        }
        if let Some(prov) = find_kv(CN_HOST_SUFFIXES, h, None) {
            return (BrainProviderRegion::DomesticCn, prov);
        }
        if let Some(prov) = find_kv(OVERSEAS_HOST_SUFFIXES, h, None) {
            return (BrainProviderRegion::Overseas, prov);
        }
        if host_matches_suffix(h, "cn") {
            return (BrainProviderRegion::DomesticCn, "cn_custom");
        }
    }
    if let Some(m) = model {
        let low = m.to_ascii_lowercase();
        if find_kv(LOCAL_MODEL_PREFIXES, &low, Some(&low)).is_some() {
            return (BrainProviderRegion::Local, "local");
        }
        let tail = low.split_once('/').map(|(_, r)| r).unwrap_or(&low);
        if let Some(prov) = find_kv(CN_MODEL_PREFIXES, &low, Some(tail)) {
            return (BrainProviderRegion::DomesticCn, prov);
        }
        if let Some(prov) = find_kv(OVERSEAS_MODEL_PREFIXES, &low, Some(tail)) {
            return (BrainProviderRegion::Overseas, prov);
        }
    }
    (BrainProviderRegion::Unknown, "unknown")
}
