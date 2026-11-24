import Root from './components/QuestionLookup.vue'
import { mount } from '../sdk/mount'
import { loadEnvironment } from './query-environment'
void loadEnvironment().then(() => mount(Root))
