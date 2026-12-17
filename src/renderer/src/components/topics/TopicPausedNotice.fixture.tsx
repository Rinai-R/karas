import { defineFixture } from '../../component-fixtures/component-fixture'
import { TopicPausedNotice } from './TopicPausedNotice'

export const paused = defineFixture({
  width: 680,
  render: () => <TopicPausedNotice />
})
