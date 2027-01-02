
const vm = require('node:vm')
const fs = require('node:fs')
const momentBox = vm.createContext({})
vm.runInContext(fs.readFileSync(MOMENT_PATH, 'utf8'), momentBox)
vm.runInContext(fs.readFileSync(TIMEZONE_PATH, 'utf8'), momentBox)
const moment = momentBox.moment
