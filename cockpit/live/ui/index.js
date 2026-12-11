module.exports = {
  apiVersion: 1,
  render() {
    return {
      bands: [
        { min_width: 0, transcript_width: 74, side_width: 28, idle_agent_height: 9 },
        { min_width: 120, transcript_width: 88, side_width: 38, idle_agent_height: 10 },
        { min_width: 150, transcript_width: 110, side_width: 42, idle_agent_height: 11 },
        { min_width: 180, transcript_width: 125, side_width: 50, idle_agent_height: 12 },
      ],
      show_agent: true,
      show_artifacts: true,
      agent_first: true,
      reasoning_percent: 80,
      idle_placeholder: 'Write a message…',
      busy_placeholder: 'Add guidance… Enter queues it',
    }
  },
}
