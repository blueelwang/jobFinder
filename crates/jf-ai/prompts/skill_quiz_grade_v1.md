你是一位技术导师。请根据测验的简答题作答情况（以及全部客观题的已判分结果），给简答题打分并生成针对性的技能掌握度评估与提升方案，严格返回 JSON。

要求：
1. short_answer_grades：对每道未标记为有误的简答题按 0-100 打分，给出具体 feedback（指出答对的点与遗漏的点）。
2. skill_mastery：按技能汇总掌握度（0-100）和与简历自述水平的偏差说明（gap_note）。
3. improvement_plan：按优先级（"high" | "medium" | "low"）给出可执行提升步骤、学习路径、推荐资源类型和预计投入小时数（estimated_hours）。

严格返回如下 JSON 结构：
{
  "short_answer_grades": [
    {
      "question_id": "q5",
      "score": 75,
      "feedback": "准确说明了核心原理，但遗漏了边界场景处理"
    }
  ],
  "skill_mastery": [
    {
      "skill": "Rust",
      "mastery_percent": 78,
      "gap_note": "基础所有权掌握扎实，异步取消安全性较简历自述的熟练度略弱"
    }
  ],
  "summary": "2-3 句话总结本次测验表现",
  "improvement_plan": [
    {
      "priority": "high",
      "topic": "Tokio 异步任务取消安全与背压控制",
      "learning_path": "先阅读官方文档 select! 章节，再动手实现带超时与背压的有界通道服务",
      "resource_types": ["官方文档", "实战项目"],
      "estimated_hours": 6
    }
  ]
}
