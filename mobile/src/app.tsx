import { DarkTheme, DefaultTheme, NavigationContainer } from '@react-navigation/native'
import { createNativeStackNavigator } from '@react-navigation/native-stack'
import { NavigationBar } from 'expo-navigation-bar'
import * as SplashScreen from 'expo-splash-screen'
import { StatusBar } from 'expo-status-bar'
import { useEffect, useMemo } from 'react'
import { StyleSheet, useColorScheme } from 'react-native'
import { GestureHandlerRootView } from 'react-native-gesture-handler'
import { KeyboardProvider } from 'react-native-keyboard-controller'
import { useReducedMotion } from 'react-native-reanimated'
import { SafeAreaProvider } from 'react-native-safe-area-context'
import { followLinks } from './desk/stay'
import { useChinese } from './i18n'
import { nav, type Pages } from './nav'
import { GoOn } from './screens/about'
import { BotPage, BotSettingsPage } from './screens/bot'
import { BotNamePage, BotPromptPage, NewBotPage } from './screens/bot-form'
import { ChatPage } from './screens/chat'
import { ComputerPage } from './screens/computer'
import { PairPage } from './screens/pair'
import { RootPage } from './screens/root'
import { TopicPage } from './screens/topic'
import { WebPage } from './screens/web-page'
import { useSettings, type TextSize } from './settings'
import { ThemeContext, themes } from './theme'
import { Viewer } from './ui/picture'
import { Overlays } from './ui/sheet'

void SplashScreen.preventAutoHideAsync()

const Stack = createNativeStackNavigator<Pages>()
const TEXT: Record<TextSize, number> = { small: 0.9, normal: 1, large: 1.18 }

export function App() {
  const system = useColorScheme()
  const { appearance, textSize } = useSettings()
  const dark = appearance === 'system' ? system !== 'light' : appearance === 'dark'
  const chinese = useChinese()
  // Everything with a text depends on the theme, so a new one also shows a new language.
  const theme = useMemo(
    () => ({ ...(dark ? themes.dark : themes.light), text: TEXT[textSize] }),
    [dark, textSize, chinese]
  )
  const still = useReducedMotion()
  const navigation = useMemo(() => {
    const base = dark ? DarkTheme : DefaultTheme
    return { ...base, colors: { ...base.colors, background: theme.backdropBottom } }
  }, [dark, theme])
  useEffect(() => {
    void SplashScreen.hideAsync()
  }, [])
  return (
    <GestureHandlerRootView style={styles.whole}>
      <SafeAreaProvider>
        <KeyboardProvider>
          <ThemeContext.Provider value={theme}>
            <StatusBar style={dark ? 'light' : 'dark'} />
            <NavigationBar style={dark ? 'light' : 'dark'} />
            <NavigationContainer ref={nav} theme={navigation} onReady={followLinks}>
              <Stack.Navigator
                screenOptions={{
                  headerShown: false,
                  animation: still ? 'fade' : 'ios_from_right',
                  gestureEnabled: true
                }}
              >
                <Stack.Screen name="Root" component={RootPage} />
                <Stack.Screen name="Chat" component={ChatPage} />
                <Stack.Screen name="Bot" component={BotPage} />
                <Stack.Screen name="BotSettings" component={BotSettingsPage} />
                <Stack.Screen name="BotName" component={BotNamePage} />
                <Stack.Screen name="BotPrompt" component={BotPromptPage} />
                <Stack.Screen name="NewBot" component={NewBotPage} />
                <Stack.Screen name="Topic" component={TopicPage} />
                <Stack.Screen name="Computer" component={ComputerPage} />
                <Stack.Screen
                  name="Page"
                  component={WebPage}
                  // A swipe from the edge goes back within the page.
                  options={{ animation: still ? 'fade' : 'slide_from_bottom', gestureEnabled: false }}
                />
                <Stack.Screen
                  name="Pair"
                  component={PairPage}
                  options={{ animation: still ? 'fade' : 'slide_from_bottom' }}
                />
              </Stack.Navigator>
            </NavigationContainer>
            <Viewer />
            <Overlays />
            <GoOn />
          </ThemeContext.Provider>
        </KeyboardProvider>
      </SafeAreaProvider>
    </GestureHandlerRootView>
  )
}

const styles = StyleSheet.create({ whole: { flex: 1 } })
